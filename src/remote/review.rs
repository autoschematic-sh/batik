use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use autoschematic_core::{
    config::AutoschematicConfig,
    connector::{OutputMapFile, PlanResponseElement},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use git2::{ErrorCode, Oid, Repository, Status};
use serde_json::{Value, json};

use super::{
    Runtime,
    agent::{Resource, output_names, root, validate_output_chain},
};
use crate::{
    agent::plan::{Outcome, Review, Row, Status as ReviewStatus},
    project,
};

const MAX_PATHS: usize = 24;

pub(super) struct PendingPlan {
    id: u64,
    config: AutoschematicConfig,
    head: (Option<String>, Option<Oid>),
    resources: Vec<Proposal>,
}

struct Proposal {
    path: PathBuf,
    resource: Resource,
    physical: Option<PathBuf>,
    local: Option<String>,
    desired: Option<String>,
    current: Option<Vec<u8>>,
    operations: Vec<PlanResponseElement>,
}

impl Runtime {
    pub(super) async fn make_review(&mut self, id: u64, paths: Vec<PathBuf>) -> Result<Value> {
        self.pending_plan = None;
        let paths = paths.into_iter().collect::<BTreeSet<_>>();
        ensure!(
            !paths.is_empty() && paths.len() <= MAX_PATHS,
            "Plan 1 to {MAX_PATHS} resource paths at a time"
        );
        let head = head()?;
        let mut rows = Vec::new();
        let mut resources = Vec::new();
        for path in paths {
            match self.propose(&path).await {
                Ok(proposal) => {
                    rows.push(proposal.row());
                    resources.push(proposal);
                }
                Err(error) => rows.push(Row {
                    path,
                    change: "Blocked".into(),
                    issue: Some(format!("{error:#}")),
                    ..Default::default()
                }),
            }
        }
        let count: usize = rows.iter().map(|row| row.operations.len()).sum();
        let (status, message) = if rows.iter().any(|row| row.issue.is_some()) {
            (
                ReviewStatus::Blocked,
                "Resolve the issues before requesting another plan.".into(),
            )
        } else if count == 0 {
            (
                ReviewStatus::NoChanges,
                "The selected resources are up to date.".into(),
            )
        } else {
            (
                ReviewStatus::Pending,
                format!(
                    "{count} operation(s) across {} resource(s)",
                    rows.iter().filter(|r| !r.operations.is_empty()).count()
                ),
            )
        };
        let review = Review {
            id,
            status,
            rows,
            message,
        };
        ensure!(
            serde_json::to_vec(&review)?.len() <= 4 * 1024 * 1024,
            "The review is too large to display. Plan fewer resources together."
        );
        for row in &review.rows {
            eprintln!(
                "{} · {}{}",
                row.change,
                row.path.display(),
                row.issue
                    .as_ref()
                    .map(|issue| format!(" · {issue}"))
                    .unwrap_or_default()
            );
            for operation in &row.operations {
                if let Some(message) = &operation.friendly_message {
                    eprintln!("  {message}");
                }
            }
        }
        if status == ReviewStatus::Pending {
            self.pending_plan = Some(PendingPlan {
                id,
                config: self.config.clone(),
                head,
                resources,
            });
        }
        Ok(json!({"review":review}))
    }

    async fn propose(&mut self, path: &Path) -> Result<Proposal> {
        let resource = self.agent_resource(path, true).await?;
        let local = project::local_copy(root(), path)?;
        let repo = Repository::open(root())?;
        if let Ok(status) = repo.status_file(path) {
            ensure!(
                !status.contains(Status::CONFLICTED),
                "Resolve the Git conflict before planning this path"
            );
        }
        if local.is_none() {
            let tree = repo
                .head()
                .context("A missing definition must be tracked in HEAD to plan a deletion")?
                .peel_to_tree()?;
            let entry = tree
                .get_path(path)
                .context("A missing definition must be tracked in HEAD to plan a deletion")?;
            ensure!(
                entry.filemode() == 0o100644,
                "Only a tracked, regular definition can be deleted"
            );
        }
        let desired = local
            .as_deref()
            .map(|text| {
                let rendered = resource.render(text)?;
                ensure!(
                    rendered.missing.is_empty(),
                    "Waiting on {}",
                    output_names(rendered.missing).join(", ")
                );
                Ok::<_, anyhow::Error>(rendered.body)
            })
            .transpose()?;
        let physical = resource.physical().await?;
        let current = resource
            .remote(physical.as_deref())
            .await?
            .map(|remote| remote.resource_definition);
        if let Some(current) = &current {
            ensure!(
                current.len() <= project::TEXT_LIMIT,
                "Remote resource exceeds the preview limit"
            );
        }
        let operations = resource
            .connector
            .plan(
                physical.as_deref().unwrap_or(&resource.address),
                current.clone(),
                desired.as_ref().map(|s| s.as_bytes().to_vec()),
            )
            .await?;
        Ok(Proposal {
            path: path.to_owned(),
            resource,
            physical,
            local,
            desired,
            current,
            operations,
        })
    }

    pub async fn review_decision(&mut self, id: u64, approve: bool) -> Result<Value> {
        ensure!(
            self.pending_plan.as_ref().is_some_and(|plan| plan.id == id),
            "This plan is no longer available"
        );
        let plan = self.pending_plan.take().unwrap();
        if !approve {
            return Ok(json!({"status":"denied","message":"The user denied this plan."}));
        }
        let check = tokio::time::timeout(Duration::from_secs(120), self.revalidate(&plan))
            .await
            .context("Plan recheck timed out. Generate a fresh plan.")
            .and_then(|r| r);
        if let Err(error) = check {
            eprintln!("Plan did not run: {error:#}");
            return Ok(json!({"status":"stale","message":format!("{error:#}")}));
        }

        let mut completed = 0;
        let mut outcomes = BTreeMap::new();
        let mut failure = None;
        for proposal in &plan.resources {
            if proposal.operations.is_empty() {
                continue;
            }
            let mut count = 0;
            let outcome = if failure.is_some() {
                Outcome::Skipped
            } else if let Err(error) = proposal.apply(&plan, &mut count).await {
                failure = Some(format!(
                    "{} · Apply stopped after {} successful operation(s). Check live state before replanning. {error:#}",
                    proposal.path.display(),
                    completed + count
                ));
                Outcome::Stopped { completed: count }
            } else {
                Outcome::Applied { completed: count }
            };
            completed += count;
            outcomes.insert(&proposal.path, outcome);
        }
        let (status, message) = match failure {
            Some(message) => (ReviewStatus::Failed, message),
            None => (
                ReviewStatus::Applied,
                format!("Applied {completed} operation(s)."),
            ),
        };
        eprintln!("{message}");
        Ok(json!({"status":status,"message":message,"completed":completed,"outcomes":outcomes}))
    }

    async fn revalidate(&mut self, plan: &PendingPlan) -> Result<()> {
        safety_lock()?;
        self.reconcile().await?;
        ensure!(
            self.config == plan.config && head()? == plan.head,
            "Project configuration or Git HEAD changed. Generate a fresh plan."
        );
        for proposal in &plan.resources {
            let current = self.propose(&proposal.path).await.with_context(|| {
                format!(
                    "Could not recheck {}. Generate a fresh plan.",
                    proposal.path.display()
                )
            })?;
            ensure!(
                proposal.matches(&current)?,
                "{} changed after review. Generate a fresh plan.",
                proposal.path.display()
            );
        }
        ensure!(
            project::config(root())? == plan.config && head()? == plan.head,
            "Project configuration or Git HEAD changed during review. Generate a fresh plan."
        );
        for proposal in &plan.resources {
            ensure!(
                project::local_copy(root(), &proposal.path)? == proposal.local,
                "{} changed during review. Generate a fresh plan.",
                proposal.path.display()
            );
        }
        Ok(())
    }
}

impl Proposal {
    fn row(&self) -> Row {
        let change = if self.operations.is_empty() {
            "No changes"
        } else if self.local.is_none() && self.current.is_some() {
            "Delete"
        } else if self.current.is_none() && self.desired.is_some() {
            "Create"
        } else {
            "Update"
        };
        let bytes = self.current.as_deref().unwrap_or_default();
        let (live, title) = match std::str::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => (std::borrow::Cow::Borrowed(text), "Live"),
            _ => (
                std::borrow::Cow::Owned(STANDARD.encode(bytes)),
                "Live (base64)",
            ),
        };
        Row {
            path: self.path.clone(),
            prefix: self.resource.prefix.clone(),
            connector: self.resource.name.clone(),
            address: Some(
                self.physical
                    .as_ref()
                    .unwrap_or(&self.resource.address)
                    .clone(),
            ),
            change: change.into(),
            issue: None,
            diff: similar::TextDiff::configure()
                .timeout(Duration::from_millis(450))
                .diff_lines(live.as_ref(), self.desired.as_deref().unwrap_or(""))
                .unified_diff()
                .header(title, "Proposed")
                .to_string(),
            operations: self.operations.clone(),
            outcome: None,
        }
    }

    fn matches(&self, other: &Self) -> Result<bool> {
        Ok(self.resource.name == other.resource.name
            && self.resource.prefix == other.resource.prefix
            && Arc::ptr_eq(&self.resource.connector, &other.resource.connector)
            && self.physical == other.physical
            && self.local == other.local
            && self.desired == other.desired
            && self.current == other.current
            && serde_json::to_value(&self.operations)? == serde_json::to_value(&other.operations)?)
    }

    async fn apply(&self, plan: &PendingPlan, completed: &mut usize) -> Result<()> {
        let resource = &self.resource;
        let mut physical = self.physical.clone();
        let local = project::local_copy(root(), &self.path)?;
        let desired = local
            .as_deref()
            .map(|text| resource.render(text))
            .transpose()?;
        ensure!(
            local == self.local
                && desired
                    .as_ref()
                    .is_none_or(|rendered| rendered.missing.is_empty())
                && desired.map(|rendered| rendered.body) == self.desired,
            "The local definition or its referenced outputs changed after review"
        );
        let remote = resource.remote(physical.as_deref()).await?;
        ensure!(
            remote.map(|state| state.resource_definition) == self.current,
            "The remote definition changed after review"
        );
        for op in &self.operations {
            let target = physical.as_deref().unwrap_or(&resource.address);
            validate_output_chain(resource.disk_prefix(), &resource.address)?;
            validate_output_chain(resource.disk_prefix(), target)?;
            ensure!(
                resource.physical().await? == physical,
                "The connector resolved a different target after review"
            );
            safety_lock()?;
            ensure!(
                project::config(root())? == plan.config && head()? == plan.head,
                "Project configuration or Git HEAD changed during apply"
            );
            ensure!(
                project::local_copy(root(), &self.path)? == self.local,
                "The local definition changed during apply"
            );
            eprintln!(
                "Applying {} · {}",
                self.path.display(),
                op.friendly_message
                    .as_deref()
                    .unwrap_or("Connector operation")
            );
            let response = tokio::time::timeout(
                Duration::from_secs(180),
                resource.connector.op_exec(target, &op.op_definition),
            )
            .await
            .context("The connector timed out while applying the operation")??;
            *completed += 1;
            if let Some(message) = response.friendly_message {
                eprintln!("  {message}");
            }
            if let Some(outputs) = response.outputs.filter(|outputs| !outputs.is_empty()) {
                let prefix = resource.disk_prefix();
                let updated = OutputMapFile::apply_output_map(prefix, &resource.address, &outputs)?;
                if updated.is_some() {
                    // A creation can acquire a physical address from the outputs it just wrote.
                    let resolved = resource.physical().await?;
                    if let Some(address) = &resolved
                        && address != &resource.address
                    {
                        OutputMapFile::write_link(prefix, address, &resource.address)?;
                    }
                    if physical.is_none() {
                        physical = resolved;
                    }
                } else {
                    OutputMapFile::delete(prefix, &resource.address)?;
                    if let Some(address) = physical
                        .as_ref()
                        .filter(|address| *address != &resource.address)
                    {
                        OutputMapFile::delete(prefix, address)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn safety_lock() -> Result<()> {
    match std::fs::symlink_metadata(root().join(".autoschematic.safety.lock")) {
        Ok(_) => bail!("The Autoschematic safety lock is set"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn head() -> Result<(Option<String>, Option<Oid>)> {
    let repo = Repository::open(root())?;
    let reference = repo.find_reference("HEAD")?;
    let target = match repo.head() {
        Ok(head) => head.target(),
        Err(error) if error.code() == ErrorCode::UnbornBranch => None,
        Err(error) => return Err(error.into()),
    };
    Ok((reference.symbolic_target().map(str::to_owned), target))
}
