mod agent;
mod review;

use crate::{builder, project};
use anyhow::{Context, Result, bail, ensure};
use autoschematic_core::{
    config::{AutoschematicConfig, Connector as Definition},
    connector::{Connector, FilterResponse, VirtToPhyResponse},
    connector_cache::ConnectorCache,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub operation: String,
    pub prefix: String,
    pub connector: String,
    pub address: PathBuf,
    pub paths: Vec<PathBuf>,
    pub overwrite: bool,
}

#[derive(Default)]
struct Instance {
    cache: Arc<ConnectorCache>,
    initialized: bool,
    claims: HashMap<PathBuf, FilterResponse>,
}

type Key = (String, String);
#[derive(Default)]
pub struct Runtime {
    pub monitor: Monitor,
    config: AutoschematicConfig,
    instances: HashMap<Key, Instance>,
    pending_plan: Option<review::PendingPlan>,
}

// Sampling a process must remain possible while it is listing or importing.
#[derive(Default, Clone)]
pub struct Monitor(Arc<Mutex<HashMap<Key, Weak<ConnectorCache>>>>);

type ProcessList = BTreeMap<String, BTreeMap<String, Value>>;

impl Monitor {
    pub async fn sample(&self) -> ProcessList {
        let caches: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        let mut processes = ProcessList::new();
        for cache in caches {
            for (key, status) in cache.top().await {
                let mut handle = json!(status)["handle_status"].clone();
                // sysinfo can report an unreaped child as Alive with zero RSS.
                // Confirm a disconnected transport before reusing that process's claims.
                if handle["Alive"]["memory"].as_u64() == Some(0)
                    && let Some((connector, _)) =
                        cache.get_connector(&key.shortname, &key.prefix).await
                    && matches!(
                        tokio::time::timeout(
                            std::time::Duration::from_secs(1),
                            connector.version()
                        )
                        .await,
                        Ok(Err(_))
                    )
                {
                    handle = json!("Dead");
                }
                processes
                    .entry(key.prefix.to_string_lossy().into_owned())
                    .or_default()
                    .insert(key.shortname, handle);
            }
        }
        processes
    }
}

fn same_instance(a: &AutoschematicConfig, b: &AutoschematicConfig, (prefix, name): &Key) -> bool {
    let (Some(a), Some(b)) = (a.prefixes.get(prefix), b.prefixes.get(prefix)) else {
        return false;
    };
    a.env == b.env
        && a.env_file == b.env_file
        && a.connectors.iter().find(|c| &c.shortname == name)
            == b.connectors.iter().find(|c| &c.shortname == name)
}

fn file_kind(response: FilterResponse) -> &'static str {
    for (flag, name) in [
        (FilterResponse::Resource, "Resource"),
        (FilterResponse::Config, "Config"),
        (FilterResponse::Bundle, "Bundle"),
        (FilterResponse::Task, "Task"),
        (FilterResponse::Metric, "Metric"),
    ] {
        if response.intersects(flag) {
            return name;
        }
    }
    "None"
}

fn scope<'a>(cfg: &'a AutoschematicConfig, path: &'a Path) -> Option<(&'a str, &'a Path)> {
    if path == Path::new(project::CONFIG) {
        return None;
    }
    cfg.prefixes.keys().find_map(|prefix| {
        let addr = if prefix == "/" {
            path
        } else {
            path.strip_prefix(prefix).ok()?
        };
        (!addr.as_os_str().is_empty()).then_some((prefix.as_str(), addr))
    })
}

impl Runtime {
    pub async fn clear(&mut self) {
        for (_, instance) in self.instances.drain() {
            instance.cache.clear().await;
        }
    }

    async fn reconcile(&mut self) -> Result<()> {
        let cfg = project::config(Path::new("."))?;
        let processes = self.monitor.sample().await;
        let stale: Vec<_> = self
            .instances
            .keys()
            .filter(|key| {
                !same_instance(&self.config, &cfg, key)
                    || processes
                        .get(&key.0)
                        .and_then(|entries| entries.get(&key.1))
                        .is_some_and(|v| v == "Dead")
            })
            .cloned()
            .collect();
        for key in stale {
            self.monitor.0.lock().unwrap().remove(&key);
            if let Some(instance) = self.instances.remove(&key) {
                instance.cache.clear().await;
            }
        }
        self.config = cfg;
        Ok(())
    }

    async fn connect(
        &mut self,
        prefix: &str,
        name: &str,
        init: bool,
    ) -> Result<Arc<dyn Connector>> {
        let def: &Definition = self
            .config
            .prefixes
            .get(prefix)
            .and_then(|p| p.connectors.iter().find(|c| c.shortname == name))
            .context("Connector is no longer configured")?;
        let instance = self
            .instances
            .entry((prefix.into(), name.into()))
            .or_default();
        let connector =
            if let Some((c, _)) = instance.cache.get_connector(name, Path::new(prefix)).await {
                c
            } else {
                let (c, mut stream) = instance
                    .cache
                    .get_or_spawn_connector(&self.config, prefix, def, None, false)
                    .await
                    .with_context(|| format!("Starting {name} in {prefix}"))?;
                self.monitor.0.lock().unwrap().insert(
                    (prefix.into(), name.into()),
                    Arc::downgrade(&instance.cache),
                );
                tokio::spawn(async move {
                    loop {
                        match stream.recv().await {
                            Ok(Some(line)) => eprintln!("{}", line.to_string_lossy()),
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            _ => break,
                        }
                    }
                });
                c
            };
        if init && !instance.initialized {
            connector
                .init()
                .await
                .with_context(|| format!("Initializing {name} in {prefix}"))?;
            instance.initialized = true;
        }
        Ok(connector)
    }

    async fn owner(
        &mut self,
        path: &Path,
        unavailable: &mut HashMap<Key, String>,
    ) -> Result<Option<(String, String, FilterResponse)>> {
        project::check_relative(path)?;
        let Some((prefix, addr)) = scope(&self.config, path) else {
            return Ok(None);
        };
        let prefix = prefix.to_owned();
        let addr = addr.to_owned();
        let names: Vec<_> = self.config.prefixes[&prefix]
            .connectors
            .iter()
            .map(|d| d.shortname.clone())
            .collect();
        for name in &names {
            if let Some(kind) = self
                .instances
                .get(&(prefix.clone(), name.clone()))
                .and_then(|i| i.claims.get(&addr))
            {
                return Ok(Some((prefix, name.clone(), *kind)));
            }
        }
        let mut failure = None;
        for name in names {
            let key = (prefix.clone(), name.clone());
            if let Some(reason) = unavailable.get(&key) {
                failure = Some(reason.clone());
                continue;
            }
            if let Err(e) = self.connect(&prefix, &name, false).await {
                let reason = format!("{e:#}");
                unavailable.insert(key, reason.clone());
                failure = Some(reason);
                continue;
            }
            let instance = self.instances.get_mut(&key).unwrap();
            match instance
                .cache
                .filter_cached(&name, Path::new(&prefix), &addr)
                .await
            {
                Ok(FilterResponse::None) => (),
                Ok(kind) => {
                    instance.claims.insert(addr, kind);
                    return Ok(Some((prefix, name, kind)));
                }
                Err(e) => failure = Some(format!("{name}: {e:#}")),
            }
        }
        if let Some(e) = failure {
            bail!("{e}")
        }
        Ok(None)
    }

    pub async fn execute(&mut self, req: Request) -> Result<Value> {
        self.reconcile().await?;
        match req.operation.as_str() {
            "sync" => return Ok(Value::Null),
            "installations" => return Ok(builder::installations(&self.config)),
            "install" => {
                // The CLI's install command acts on all packages in the current configuration.
                let mut command = tokio::process::Command::new("autoschematic");
                if std::env::var_os("CARGO_TERM_COLOR").is_none() {
                    command.env("CARGO_TERM_COLOR", "always");
                }
                let result = command
                    .arg("install")
                    .stdout(std::process::Stdio::from(std::io::stderr()))
                    .stderr(std::process::Stdio::inherit())
                    .stdin(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .status()
                    .await
                    .context("Running autoschematic install")?;
                ensure!(
                    result.success(),
                    "autoschematic install exited with {result}"
                );
                return Ok(builder::installations(&self.config));
            }
            "classify" => {
                let mut kinds = BTreeMap::new();
                let mut unavailable = HashMap::new();
                let mut errors = BTreeSet::new();
                for path in req.paths {
                    match self.owner(&path, &mut unavailable).await {
                        Ok(owner) => {
                            kinds.insert(
                                path,
                                owner
                                    .map(|(_, _, kind)| file_kind(kind).to_owned())
                                    .unwrap_or_else(|| "None".into()),
                            );
                        }
                        Err(e) => {
                            errors.insert(format!("{e:#}"));
                        }
                    }
                }
                for error in errors {
                    eprintln!("{error}");
                }
                return Ok(json!(kinds));
            }
            "scan" => return self.scan(&req.address, req.overwrite, false).await,
            _ => (),
        }
        let rescan = req.operation == "rescan";
        let (prefix, name, address) = if rescan {
            let (prefix, name, kind) = self
                .owner(&req.address, &mut HashMap::new())
                .await?
                .context("No connector claims this file")?;
            ensure!(
                kind.intersects(FilterResponse::Resource),
                "The connector classifies this file as {}",
                file_kind(kind)
            );
            let address = scope(&self.config, &req.address).unwrap().1.to_owned();
            (prefix, name, address)
        } else {
            (req.prefix, req.connector, req.address)
        };
        let connector = self.connect(&prefix, &name, true).await?;
        if req.operation == "list" {
            let mut paths = BTreeSet::new();
            for partition in connector.subpaths().await? {
                for path in connector.list(&partition).await? {
                    project::check_relative(&path)?;
                    paths.insert(path);
                }
            }
            return Ok(json!({"paths":paths}));
        }
        project::check_relative(&address)?;
        let (physical, virt) = if rescan {
            let physical = match connector.addr_virt_to_phy(&address).await? {
                VirtToPhyResponse::Null(p) | VirtToPhyResponse::Present(p) => p,
                VirtToPhyResponse::NotPresent => {
                    bail!("No remote address is recorded for this file")
                }
                VirtToPhyResponse::Deferred(_) => {
                    bail!("The remote address depends on unresolved outputs")
                }
            };
            (physical, address)
        } else {
            ensure!(req.operation == "get", "Unknown connector operation");
            let virt = connector
                .addr_phy_to_virt(&address)
                .await?
                .unwrap_or_else(|| address.clone());
            (address, virt)
        };
        project::check_relative(&physical)?;
        let body = connector.get(&physical).await?;
        let missing = body.is_none();
        ensure!(rescan || !missing, "The remote resource does not exist");
        let (target, content, outputs) = match body {
            Some(body) => (
                if !rescan && virt == physical {
                    body.virt_addr.unwrap_or(virt)
                } else {
                    virt
                },
                project::text(body.resource_definition)?,
                body.outputs.unwrap_or_default(),
            ),
            None => (virt, String::new(), Default::default()),
        };
        let path = project::under_prefix(&prefix, &target)?;
        let local = project::local_copy(Path::new("."), &path)?;
        let comparison = local.as_ref().map(|s| crate::diff::compare(s, &content));
        Ok(
            json!({ "path":path, "prefix":prefix, "connector":name, "physical":physical, "content":content, "outputs":outputs,
            "exists":local.is_some(),"local":local,"comparison":comparison,"missing":missing }),
        )
    }

    async fn scan(&mut self, folder: &Path, overwrite: bool, agent: bool) -> Result<Value> {
        if !folder.as_os_str().is_empty() {
            project::check_relative(folder)?;
        }
        ensure!(
            project::resolve_components(Path::new("."), folder)?.is_dir(),
            "Select a project folder"
        );
        let mut targets = Vec::new();
        for (prefix, def) in &self.config.prefixes {
            let base = Path::new(if prefix == "/" { "" } else { prefix });
            let subpath = if let Ok(sub) = folder.strip_prefix(base) {
                sub
            } else if base.starts_with(folder) {
                Path::new("")
            } else {
                continue;
            };
            for c in &def.connectors {
                targets.push((prefix.clone(), c.shortname.clone(), subpath.to_owned()));
            }
        }
        ensure!(
            !targets.is_empty(),
            "There are no configured connectors under this folder"
        );
        let mut count = 0;
        let mut errors = Vec::new();
        targets.sort();
        for (prefix, name, subpath) in targets {
            if let Err(error) = self
                .import_subpath(&prefix, &name, &subpath, (overwrite, agent), &mut count)
                .await
            {
                let message = format!("{prefix} / {name}: {error:#}");
                eprintln!("{message}");
                errors.push(message);
            }
        }
        ensure!(
            errors.is_empty(),
            "Imported {count} resources.\n{}",
            errors.join("\n")
        );
        Ok(json!({"count":count}))
    }

    async fn import_subpath(
        &mut self,
        prefix: &str,
        name: &str,
        subpath: &Path,
        (overwrite, agent): (bool, bool),
        count: &mut usize,
    ) -> Result<()> {
        let c = self.connect(prefix, name, true).await?;
        let mut seen = BTreeSet::new();
        for partition in c.subpaths().await? {
            let partition_scope = partition.strip_prefix(".").unwrap_or(&partition);
            if !partition_scope.starts_with(subpath) && !subpath.starts_with(partition_scope) {
                continue;
            }
            for physical in c.list(&partition).await? {
                project::check_relative(&physical)?;
                if !physical.starts_with(subpath) || !seen.insert(physical.clone()) {
                    continue;
                }
                if project::in_other_group_prefix(Path::new("."), &self.config, prefix, &physical)?
                {
                    continue;
                }
                let virt = c
                    .addr_phy_to_virt(&physical)
                    .await?
                    .unwrap_or_else(|| physical.clone());
                let Some(body) = c.get(&physical).await? else {
                    continue;
                };
                let virt = if virt == physical {
                    body.virt_addr.unwrap_or(virt)
                } else {
                    virt
                };
                let path = project::under_prefix(prefix, &virt)?;
                if !virt.starts_with(subpath) {
                    continue;
                }
                if agent
                    && (!agent::definition_path(&path)
                        || !c.filter(&virt).await?.intersects(FilterResponse::Resource))
                {
                    continue;
                }
                if agent {
                    agent::checked_definition(&path)?;
                }
                if !overwrite && project::resolve_components(Path::new("."), &path)?.try_exists()? {
                    eprintln!("Preserved {}", path.display());
                    continue;
                }
                project::write_import(
                    Path::new("."),
                    prefix,
                    name,
                    &physical,
                    &path,
                    &body.resource_definition,
                    body.outputs.unwrap_or_default(),
                    overwrite,
                )?;
                *count += 1;
                eprintln!("Imported {}", path.display());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_roles_and_connector_changes_follow_process_identity() -> Result<()> {
        assert_eq!(
            file_kind(FilterResponse::Resource | FilterResponse::Task),
            "Resource"
        );
        assert_eq!(file_kind(FilterResponse::Config), "Config");
        let cfg = project::parse_config(
            r#"AutoschematicConfig(prefixes: {"dev": Prefix(connectors: [
            Connector(shortname:"one", spec:Binary(path:"one")),
            Connector(shortname:"two", spec:Binary(path:"two")),
        ])})"#,
        )?;
        let mut changed = cfg.clone();
        changed
            .prefixes
            .get_mut("dev")
            .unwrap()
            .connectors
            .remove(0);
        assert!(same_instance(&cfg, &changed, &("dev".into(), "two".into())));
        assert!(!same_instance(
            &cfg,
            &changed,
            &("dev".into(), "one".into())
        ));
        changed
            .prefixes
            .get_mut("dev")
            .unwrap()
            .env
            .insert("PROFILE".into(), "new".into());
        assert!(!same_instance(
            &cfg,
            &changed,
            &("dev".into(), "two".into())
        ));
        assert_eq!(
            scope(&cfg, Path::new("dev/one/file")),
            Some(("dev", Path::new("one/file")))
        );
        assert!(scope(&cfg, Path::new("development/one/file")).is_none());
        Ok(())
    }
}
