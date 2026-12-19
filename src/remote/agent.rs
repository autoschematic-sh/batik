use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

use anyhow::{Context, Result, bail, ensure};
use autoschematic_core::{
    bundle::BundleMapFile,
    config::Spec,
    connector::{Connector, FilterResponse, GetResourceResponse, OutputMapFile, VirtToPhyResponse},
    template::{self, ReadOutput, TemplateResourceResult},
};
use git2::{Repository, Status, StatusOptions};
use serde::Serialize;
use serde_json::{Value, json};

use super::{Request, Runtime, scope};
use crate::{agent::tool::Tool, builder, map, project};

pub(super) fn root() -> &'static Path {
    Path::new(".")
}
const PAGE: usize = 80;

#[derive(Clone)]
pub(super) struct Resource {
    pub prefix: String,
    pub name: String,
    pub address: PathBuf,
    pub connector: Arc<dyn Connector>,
}

impl Resource {
    pub fn disk_prefix(&self) -> &Path {
        Path::new(if self.prefix == "/" { "" } else { &self.prefix })
    }

    pub async fn physical(&self) -> Result<Option<PathBuf>> {
        validate_output_chain(self.disk_prefix(), &self.address)?;
        match self.connector.addr_virt_to_phy(&self.address).await? {
            VirtToPhyResponse::NotPresent => Ok(None),
            VirtToPhyResponse::Deferred(outputs) => {
                bail!("Waiting on {}", output_names(outputs).join(", "))
            }
            VirtToPhyResponse::Present(path) | VirtToPhyResponse::Null(path) => {
                project::check_relative(&path)?;
                validate_output_chain(self.disk_prefix(), &path)?;
                Ok(Some(path))
            }
        }
    }

    pub async fn remote(&self, physical: Option<&Path>) -> Result<Option<GetResourceResponse>> {
        match physical {
            Some(path) => self.connector.get(path).await,
            None => Ok(None),
        }
    }

    pub fn render(&self, content: &str) -> Result<TemplateResourceResult> {
        for output in template::get_read_outputs(content) {
            validate_output_chain(self.disk_prefix(), &output.addr)?;
        }
        template::template_config(self.disk_prefix(), content)
    }
}

impl Runtime {
    pub async fn agent_call(&mut self, id: u64, tool: Tool) -> Result<Value> {
        self.reconcile().await?;
        match tool {
            Tool::Project => {
                let project = project::open(root())?;
                let settings = self.config.prefixes.iter().map(|(name, prefix)| {
                    let connectors = prefix.connectors.iter().map(|connector| json!({
                        "name": connector.shortname,
                        "spec": &connector.spec,
                        "catalogue_install": builder::catalogue_package(connector).is_ok(),
                        "kubeconfig": connector.env.get("KUBECONFIG"),
                        "aws_profile": connector.env.get("AWS_PROFILE"),
                        "aws_region": connector.env.get("AWS_REGION"),
                    })).collect::<Vec<_>>();
                    (name, json!({"description":prefix.description,"resource_group":prefix.resource_group,"connectors":connectors}))
                }).collect::<BTreeMap<_,_>>();
                Ok(json!({"project":project,"settings":settings}))
            }
            Tool::Catalogue => {
                Ok(json!({"connectors":builder::CATALOGUE.keys().collect::<Vec<_>>()}))
            }
            Tool::Files { folder, offset } => self.agent_files(&folder, offset),
            Tool::Read { path, offset } => {
                self.definition(
                    &path,
                    false,
                    FilterResponse::Resource | FilterResponse::Config | FilterResponse::Bundle,
                )
                .await?;
                let content = project::read(root(), &path)?;
                ensure!(
                    content.is_char_boundary(offset),
                    "Use the byte offset returned by the previous read"
                );
                let end = content.floor_char_boundary((offset + 16 * 1024).min(content.len()));
                Ok(
                    json!({"path":path,"revision":map::stamp(&content)?,"content":&content[offset..end],
                    "next_offset":(end < content.len()).then_some(end)}),
                )
            }
            Tool::Write {
                path,
                content,
                revision,
            } => {
                self.definition(
                    &path,
                    false,
                    FilterResponse::Resource | FilterResponse::Config | FilterResponse::Bundle,
                )
                .await?;
                project::text(content.as_bytes().to_vec())?;
                match (project::local_copy(root(), &path)?, revision) {
                    (Some(old), Some(revision)) => {
                        verify_revision(&old, &revision)?;
                        project::save(root(), &path, &old, &content)?;
                    }
                    (None, None) => project::write_new(root(), &path, &content)?,
                    _ => bail!(
                        "Read the current definition before replacing it, or omit the revision to create a new one"
                    ),
                }
                Ok(json!({"path":path,"revision":map::stamp(&content)?}))
            }
            Tool::Delete { path, revision } => {
                self.definition(
                    &path,
                    false,
                    FilterResponse::Resource | FilterResponse::Config | FilterResponse::Bundle,
                )
                .await?;
                verify_revision(&project::read(root(), &path)?, &revision)?;
                fs::remove_file(project::resolve_components(root(), &path)?)?;
                Ok(json!({"deleted":path}))
            }
            Tool::AddPrefix { prefix } => change_config("addPrefix", &prefix, ""),
            Tool::RemovePrefix { prefix } => change_config("removePrefix", &prefix, ""),
            Tool::AddConnector {
                prefix,
                connector,
                source_prefix,
            } => {
                if let Some(origin) = source_prefix {
                    builder::copy_connector(root(), &prefix, &connector, &origin)?;
                    Ok(json!({"updated":project::CONFIG}))
                } else {
                    change_config("addConnector", &prefix, &connector)
                }
            }
            Tool::RemoveConnector { prefix, connector } => {
                change_config("removeConnector", &prefix, &connector)
            }
            Tool::SetPrefixOption {
                prefix,
                option,
                value,
            } => {
                builder::set_prefix_option(root(), &prefix, option, value.as_deref())?;
                Ok(json!({"updated":project::CONFIG}))
            }
            Tool::SetConnectorOption {
                prefix,
                connector,
                option,
                value,
            } => {
                builder::set_connector_option(
                    root(),
                    &prefix,
                    &connector,
                    option,
                    value.as_deref(),
                )?;
                Ok(json!({"updated":project::CONFIG}))
            }
            Tool::Install { prefix, connector } => {
                let definition = self.agent_connector_def(&prefix, &connector)?;
                let (mut command, package, version) = match &definition.spec {
                    Spec::Cargo {
                        name,
                        version,
                        git,
                        features,
                        ..
                    } => {
                        let mut command = tokio::process::Command::new("cargo");
                        command.args(["install", "--locked"]);
                        if let Ok((_, pin)) = builder::catalogue_package(definition) {
                            command.args(["--version", &format!("={pin}")]);
                        } else if let Some(git) = git {
                            command.args(["--git", git]);
                        } else if let Some(version) = version {
                            command.args(["--version", version]);
                        }
                        if let Some(features) = features {
                            command.args(["--features", &features.join(",")]);
                        }
                        command.args(["--", name]);
                        (command, name.clone(), version.clone())
                    }
                    Spec::Pip { name, version, .. } => {
                        let mut command = tokio::process::Command::new("pip");
                        command.args(["install", "--"]).arg(
                            version
                                .as_ref()
                                .map(|v| format!("{name}~={v}"))
                                .unwrap_or_else(|| name.clone()),
                        );
                        (command, name.clone(), version.clone())
                    }
                    _ => {
                        self.connect(&prefix, &connector, false).await?;
                        return Ok(json!({"available":connector}));
                    }
                };
                let directory = tempfile::tempdir()?;
                eprintln!("Installing {package} for {prefix}");
                let status = command
                    .current_dir(directory.path())
                    .stdin(Stdio::null())
                    .stdout(Stdio::from(std::io::stderr()))
                    .stderr(Stdio::inherit())
                    .kill_on_drop(true)
                    .status()
                    .await
                    .context("Installing the configured connector")?;
                ensure!(
                    status.success(),
                    "Connector installation exited with {status}"
                );
                let key = (prefix, connector);
                self.monitor.0.lock().unwrap().remove(&key);
                if let Some(instance) = self.instances.remove(&key) {
                    instance.cache.clear().await;
                }
                Ok(json!({"installed":package,"version":version}))
            }
            Tool::ListRemote {
                prefix,
                connector,
                offset,
            } => {
                self.agent_connector_def(&prefix, &connector)?;
                let data = self
                    .execute(Request {
                        operation: "list".into(),
                        prefix,
                        connector,
                        ..Default::default()
                    })
                    .await?;
                let paths = data["paths"]
                    .as_array()
                    .context("Missing remote addresses")?;
                Ok(page(paths.iter(), paths.len(), offset, PAGE))
            }
            Tool::Scan { folder, overwrite } => {
                check_folder(&folder)?;
                self.scan(&folder, overwrite, true).await
            }
            Tool::Import {
                prefix,
                connector,
                address,
                overwrite,
            } => {
                self.agent_connector_def(&prefix, &connector)?;
                let snapshot = self
                    .execute(Request {
                        operation: "get".into(),
                        prefix: prefix.clone(),
                        connector: connector.clone(),
                        address: address.clone(),
                        ..Default::default()
                    })
                    .await?;
                let path: PathBuf = serde_json::from_value(snapshot["path"].clone())?;
                checked_definition(&path)?;
                let owner = self.agent_resource(&path, false).await?;
                ensure!(
                    owner.prefix == prefix && owner.name == connector,
                    "Import target belongs to a different connector"
                );
                let content = snapshot["content"]
                    .as_str()
                    .context("Missing remote definition")?;
                project::write_import(
                    root(),
                    &prefix,
                    &connector,
                    &address,
                    &path,
                    content.as_bytes(),
                    serde_json::from_value(snapshot["outputs"].clone())?,
                    overwrite,
                )?;
                Ok(json!({"imported":path,"revision":map::stamp(content)?}))
            }
            Tool::Templates {
                prefix,
                connector,
                offset,
            } => {
                self.agent_connector_def(&prefix, &connector)?;
                let connector = self.connect(&prefix, &connector, false).await?;
                let templates = connector.get_skeletons().await?;
                let rows = templates.iter().map(|template| {
                    json!({
                        "path":project::under_prefix(&prefix, &template.addr).ok(),
                        "content":std::str::from_utf8(&template.body).ok(),
                    })
                });
                Ok(page(rows, templates.len(), offset, 8))
            }
            Tool::KubeContexts { prefix } => builder::kube_contexts(root(), &prefix),
            Tool::Unbundle { path } => self.unbundle(&path).await,
            Tool::Render { path } => {
                let resource = self
                    .definition(
                        &path,
                        false,
                        FilterResponse::Resource | FilterResponse::Config | FilterResponse::Bundle,
                    )
                    .await?;
                let content = project::read(root(), &path)?;
                let rendered = resource.render(&content)?;
                Ok(
                    json!({"path":path,"content":rendered.body,"missing":output_names(rendered.missing)}),
                )
            }
            Tool::Drift { path } => {
                let resource = self.agent_resource(&path, true).await?;
                let desired = project::local_copy(root(), &path)?;
                let resolved = desired
                    .as_deref()
                    .map(|text| resource.render(text))
                    .transpose()?;
                let physical = resource.physical().await?;
                let current = resource.remote(physical.as_deref()).await?;
                let status = match (&resolved, &current) {
                    (Some(local), _) if !local.missing.is_empty() => "waiting_on_outputs",
                    (Some(local), Some(remote)) => {
                        if resource
                            .connector
                            .eq(
                                &resource.address,
                                &remote.resource_definition,
                                local.body.as_bytes(),
                            )
                            .await?
                        {
                            "in_sync"
                        } else {
                            "drifted"
                        }
                    }
                    (Some(_), None) => "missing_remote",
                    (None, Some(_)) => "missing_local",
                    (None, None) => "absent",
                };
                Ok(json!({"path":path,"status":status,"physical":physical,
                    "revision":desired.as_deref().map(map::stamp).transpose()?,
                    "local":desired,
                    "remote":current.map(|state| project::text(state.resource_definition)).transpose()?,
                    "missing":resolved.map(|result| output_names(result.missing)),
                }))
            }
            Tool::AcceptRemote { path, revision } => {
                let resource = self.agent_resource(&path, true).await?;
                let physical = resource
                    .physical()
                    .await?
                    .context("The resource has no recorded remote address")?;
                let current = resource
                    .remote(Some(&physical))
                    .await?
                    .context("The remote resource is absent")?;
                let local = project::read(root(), &path)?;
                verify_revision(&local, &revision)?;
                let mut content = project::text(current.resource_definition)?;
                if !template::get_read_outputs(&local).is_empty() {
                    let resolved = resource.render(&local)?;
                    let mut references = BTreeMap::<_, Vec<_>>::new();
                    for (reference, value) in resolved.found {
                        references
                            .entry(value)
                            .or_default()
                            .push(reference.into_string());
                    }
                    // Replace unambiguous full quoted values so an ID embedded in another
                    // field or in a newly written reference is left alone.
                    for (value, references) in references {
                        if value.len() >= 8 && references.len() == 1 {
                            let literal = serde_json::to_string(&value)?;
                            let target = serde_json::to_string(&references[0])?;
                            content = content.replace(&literal, &target);
                        }
                    }
                }
                project::write_import(
                    root(),
                    &resource.prefix,
                    &resource.name,
                    &physical,
                    &path,
                    content.as_bytes(),
                    current.outputs.unwrap_or_default(),
                    true,
                )?;
                Ok(json!({"updated":path,"revision":map::stamp(&content)?}))
            }
            Tool::Plan { paths } => self.make_review(id, paths).await,
            Tool::FocusContext { .. } => bail!("Context is managed by the chat harness"),
        }
    }

    pub(super) fn agent_connector_def(
        &self,
        prefix: &str,
        name: &str,
    ) -> Result<&super::Definition> {
        self.config
            .prefixes
            .get(prefix)
            .and_then(|p| p.connectors.iter().find(|c| c.shortname == name))
            .context("The connector is no longer configured")
    }

    pub(super) async fn agent_resource(&mut self, path: &Path, init: bool) -> Result<Resource> {
        self.definition(path, init, FilterResponse::Resource).await
    }

    async fn definition(
        &mut self,
        path: &Path,
        init: bool,
        roles: FilterResponse,
    ) -> Result<Resource> {
        checked_definition(path)?;
        let (prefix, address) =
            scope(&self.config, path).context("The path is outside the configured prefixes")?;
        let prefix = prefix.to_owned();
        let address = address.to_owned();
        let names = self.config.prefixes[&prefix]
            .connectors
            .iter()
            .map(|connector| connector.shortname.clone())
            .collect::<Vec<_>>();
        let mut found = None;
        let mut errors = Vec::new();
        for name in names {
            let connector = match self.connect(&prefix, &name, false).await {
                Ok(connector) => connector,
                Err(error) => {
                    errors.push(format!("{name}: {error:#}"));
                    continue;
                }
            };
            match connector.filter(&address).await {
                Ok(kind) if kind.intersects(roles) => {
                    ensure!(
                        found.is_none(),
                        "Multiple connectors claim {}",
                        path.display()
                    );
                    found = Some(name);
                }
                Ok(_) => {}
                Err(error) => errors.push(format!("{name}: {error:#}")),
            }
        }
        let name = found.with_context(|| {
            if errors.is_empty() {
                format!(
                    "No installed connector claims {} for this operation",
                    path.display()
                )
            } else {
                format!(
                    "No connector claimed {}. {}",
                    path.display(),
                    errors.join(" · ")
                )
            }
        })?;
        let connector = self.connect(&prefix, &name, init).await?;
        Ok(Resource {
            prefix,
            name,
            address,
            connector,
        })
    }

    async fn unbundle(&mut self, path: &Path) -> Result<Value> {
        let owner = self.definition(path, false, FilterResponse::Bundle).await?;
        let input = project::read(root(), path)?;
        let rendered = owner.render(&input)?;
        ensure!(
            rendered.missing.is_empty(),
            "Bundle is waiting on {}",
            output_names(rendered.missing).join(", ")
        );
        let elements = owner
            .connector
            .unbundle(&owner.address, rendered.body.as_bytes())
            .await?;
        let mut changes = BTreeMap::new();
        let mut children = Vec::new();
        for item in elements {
            let child = project::under_prefix(&owner.prefix, &item.addr)?;
            ensure!(
                child != path
                    && scope(&self.config, &child).is_some_and(|(p, _)| p == owner.prefix),
                "Bundle output crosses its prefix or replaces its parent"
            );
            self.definition(
                &child,
                false,
                FilterResponse::Resource | FilterResponse::Bundle | FilterResponse::Config,
            )
            .await?;
            let body = project::text(item.contents)?;
            let map = BundleMapFile::path(owner.disk_prefix(), &item.addr);
            let link = project::local_copy(root(), &map)?;
            let prior = project::local_copy(root(), &child)?;
            if let Some(link) = &link {
                ensure!(
                    matches!(ron::from_str::<BundleMapFile>(link)?, BundleMapFile::ChildOf { parent } if parent == owner.address),
                    "{} belongs to another bundle",
                    child.display()
                );
            } else {
                ensure!(
                    prior.is_none(),
                    "{} already exists outside this bundle",
                    child.display()
                );
            }
            ensure!(
                changes.insert(child.clone(), (prior, body)).is_none(),
                "Bundle repeated {}",
                child.display()
            );
            changes.insert(
                map,
                (
                    link,
                    ron::to_string(&BundleMapFile::ChildOf {
                        parent: owner.address.clone(),
                    })?,
                ),
            );
            children.push(child);
        }
        for target in changes.keys() {
            ensure!(
                !target
                    .ancestors()
                    .skip(1)
                    .any(|parent| changes.contains_key(parent)),
                "Bundle outputs conflict at {}",
                target.display()
            );
        }
        ensure!(
            project::read(root(), path)? == input,
            "The bundle changed during expansion"
        );
        // Publish ownership before child files so interrupted expansions can be retried.
        let maps = owner.disk_prefix().join(".bundle");
        for (target, (old, new)) in changes
            .iter()
            .filter(|(p, _)| p.starts_with(&maps))
            .chain(changes.iter().filter(|(p, _)| !p.starts_with(&maps)))
        {
            match old {
                Some(original) if original == new => {}
                Some(original) => project::save(root(), target, original, new)?,
                None => project::write_new(root(), target, new)?,
            }
        }
        for child in &children {
            eprintln!("Expanded {}", child.display());
        }
        Ok(json!({"bundle":path,"children":children}))
    }

    fn agent_files(&self, folder: &Path, offset: usize) -> Result<Value> {
        check_folder(folder)?;
        let repo = Repository::open(root())?;
        let mut options = StatusOptions::new();
        options
            .include_unmodified(true)
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .exclude_submodules(true)
            .no_refresh(true)
            .disable_pathspec_match(true);
        if let Some(folder) = folder.to_str().filter(|folder| !folder.is_empty()) {
            options.pathspec(folder);
        }
        let statuses = repo.statuses(Some(&mut options))?;
        let rows = statuses.iter().filter_map(|entry| {
            let path = Path::new(entry.path()?);
            if !definition_path(path) || scope(&self.config, path).is_none() {
                return None;
            }
            let status = entry.status();
            Some(json!({
                "path":path, "working_tree":git_status(status, false), "index":git_status(status, true)
            }))
        }).collect::<Vec<_>>();
        Ok(page(rows.iter(), rows.len(), offset, PAGE))
    }
}

pub(super) fn checked_definition(path: &Path) -> Result<()> {
    ensure!(
        definition_path(path),
        "Choose a connector-owned file in the project"
    );
    let target = project::resolve_components(root(), path)?;
    match target.metadata() {
        Ok(metadata) => {
            ensure!(metadata.is_file(), "Choose a regular resource file");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                ensure!(
                    metadata.permissions().mode() & 0o111 == 0,
                    "Executable files are outside the agent's resource scope"
                );
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub(super) fn definition_path(path: &Path) -> bool {
    safe_path(path)
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "autoschematic.ron"
                        | "autoschematic.lock.ron"
                        | "autoschematic.rbac.ron"
                        | "autoschematic.connector.ron"
                )
            })
}

fn safe_path(path: &Path) -> bool {
    project::check_relative(path).is_ok()
        && path.components().all(|part| {
            part.as_os_str().to_str().is_some_and(|p| {
                !p.starts_with('.')
                    && !p.ends_with(['.', ' '])
                    && !p.contains([':', '\\'])
                    && !p.chars().any(char::is_control)
            })
        })
}

fn check_folder(path: &Path) -> Result<()> {
    ensure!(
        path.as_os_str().is_empty() || safe_path(path),
        "Choose a project-relative folder"
    );
    project::resolve_components(root(), path)?;
    Ok(())
}

fn change_config(action: &str, prefix: &str, connector: &str) -> Result<Value> {
    ensure!(
        prefix == "/" || safe_path(Path::new(prefix)),
        "Choose a visible project-relative prefix"
    );
    builder::change(root(), action, prefix, connector)?;
    Ok(json!({"updated":project::CONFIG}))
}

fn verify_revision(content: &str, revision: &str) -> Result<()> {
    ensure!(
        map::stamp(content)? == revision,
        "The definition changed on disk. Read it again before editing."
    );
    Ok(())
}

fn git_status(status: Status, index: bool) -> &'static str {
    let flags = if index {
        [
            Status::INDEX_NEW,
            Status::INDEX_MODIFIED,
            Status::INDEX_DELETED,
            Status::INDEX_RENAMED,
            Status::INDEX_TYPECHANGE,
        ]
    } else {
        [
            Status::WT_NEW,
            Status::WT_MODIFIED,
            Status::WT_DELETED,
            Status::WT_RENAMED,
            Status::WT_TYPECHANGE,
        ]
    };
    if status.contains(Status::CONFLICTED) {
        "conflicted"
    } else {
        flags
            .into_iter()
            .zip(["added", "modified", "deleted", "renamed", "type_changed"])
            .find_map(|(flag, name)| status.contains(flag).then_some(name))
            .unwrap_or("unchanged")
    }
}

fn page<T: Serialize>(
    rows: impl Iterator<Item = T>,
    total: usize,
    offset: usize,
    limit: usize,
) -> Value {
    let items = rows.skip(offset).take(limit).collect::<Vec<_>>();
    let end = offset.saturating_add(items.len());
    json!({"items":items,"total":total,"next_offset":(end < total).then_some(end)})
}

pub(super) fn output_names(outputs: impl IntoIterator<Item = ReadOutput>) -> Vec<String> {
    let mut names = outputs
        .into_iter()
        .map(|output| output.into_string())
        .collect::<Vec<_>>();
    names.sort();
    names
}

pub(super) fn validate_output_chain(prefix: &Path, address: &Path) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut address = address.to_owned();
    loop {
        project::check_relative(&address)?;
        ensure!(
            seen.len() < 64 && seen.insert(address.clone()),
            "Output-map links do not terminate"
        );
        project::resolve_components(root(), &OutputMapFile::path(prefix, &address))?;
        match OutputMapFile::read(prefix, &address)? {
            Some(OutputMapFile::PointerToVirtual(next)) => address = next,
            _ => return Ok(()),
        }
    }
}
