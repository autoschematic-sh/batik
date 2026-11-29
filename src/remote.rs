use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use autoschematic_core::{
    config::Spec,
    connector::{FilterResponse, VirtToPhyResponse},
    connector_cache::ConnectorCache,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::project;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub operation: String,
    pub prefix: String,
    pub connector: String,
    pub address: PathBuf,
}

async fn execute(cache: &ConnectorCache, req: Request) -> Result<Value> {
    let root = Path::new(".");
    let cfg = project::config(root)?;
    let prefix = cfg
        .prefixes
        .get(&req.prefix)
        .context("Prefix is no longer configured")?;
    let def = prefix
        .connectors
        .iter()
        .find(|c| c.shortname == req.connector)
        .context("Connector is no longer configured")?;
    let start = Instant::now();
    eprintln!("Starting {} for prefix {}…", def.shortname, req.prefix);
    let (connector, mut inbox) = cache
        .get_or_spawn_connector(&cfg, &req.prefix, def, None, false)
        .await
        .with_context(|| match &def.spec {
            Spec::Cargo { name, .. } => format!(
                "Starting {}. Check that {name} is installed with Cargo",
                def.shortname
            ),
            _ => format!("Starting connector {}", def.shortname),
        })?;
    tokio::spawn(async move {
        loop {
            match inbox.recv().await {
                Ok(Some(line)) => eprintln!("{}", line.to_string_lossy()),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                _ => break,
            }
        }
    });
    if req.operation == "templates" {
        let mut templates = Vec::new();
        for skeleton in connector
            .get_skeletons()
            .await
            .context("Loading connector templates")?
        {
            project::check_relative(&skeleton.addr)?;
            templates
                .push(json!({"path": skeleton.addr, "content": project::text(skeleton.body)?}));
        }
        return Ok(json!({"templates": templates}));
    }
    connector.init().await.context("Initializing connector")?;
    eprintln!("Connector ready ({:.2}s)", start.elapsed().as_secs_f64());

    if req.operation == "list" {
        let mut paths = BTreeSet::new();
        for partition in connector.subpaths().await? {
            eprintln!("Listing {}…", partition.display());
            for path in connector
                .list(&partition)
                .await
                .context("Listing remote resources")?
            {
                project::check_relative(&path)?;
                paths.insert(path);
            }
        }
        eprintln!(
            "Listed {} resources in {:.2}s",
            paths.len(),
            start.elapsed().as_secs_f64()
        );
        return Ok(json!({ "paths": paths }));
    }

    project::check_relative(&req.address)?;
    let (physical, virtual_path) = match req.operation.as_str() {
        "get" => {
            let virt = connector
                .addr_phy_to_virt(&req.address)
                .await?
                .unwrap_or_else(|| req.address.clone());
            (req.address, virt)
        }
        "compare" => {
            if connector.filter(&req.address).await? != FilterResponse::Resource {
                bail!("{} does not manage this file", def.shortname);
            }
            let physical = match connector.addr_virt_to_phy(&req.address).await? {
                VirtToPhyResponse::Null(p) | VirtToPhyResponse::Present(p) => p,
                VirtToPhyResponse::NotPresent => bail!(
                    "No remote address is recorded for this file. List its connector to inspect the available resources."
                ),
                VirtToPhyResponse::Deferred(_) => {
                    bail!("The remote address depends on unresolved outputs")
                }
            };
            (physical, req.address)
        }
        _ => bail!("Unknown connector request"),
    };

    eprintln!("Fetching {}…", physical.display());
    let body = connector
        .get(&physical)
        .await
        .context("Fetching remote resource")?;
    let Some(body) = body else {
        if req.operation == "compare" {
            return Ok(
                json!({"path": project::under_prefix(&req.prefix, &virtual_path)?, "content": "", "missing": true}),
            );
        }
        bail!("The remote resource does not exist");
    };
    let target = if virtual_path == physical && req.operation == "get" {
        body.virt_addr.unwrap_or(virtual_path)
    } else {
        virtual_path
    };
    let path = project::under_prefix(&req.prefix, &target)?;
    let content = project::text(body.resource_definition)?;
    Ok(json!({ "path": path, "content": content, "outputs": body.outputs.unwrap_or_default() }))
}

// The helper owns the connector's cwd. Closing its stdin cancels the request
// when a user switches projects, selects a different resource, or quits.
pub fn worker(arg: &str) -> Result<()> {
    let req = serde_json::from_str(arg)?;
    let (closed, eof) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0_u8]);
        let _ = closed.send(());
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let result = rt.block_on(async {
        let cache = ConnectorCache::default();
        let result = tokio::select! {
            result = tokio::time::timeout(Duration::from_secs(120), execute(&cache, req)) =>
                result.context("The connector did not respond within two minutes").and_then(|r|r),
            _ = eof => Err(anyhow::anyhow!("Request cancelled")),
        };
        cache.clear().await;
        result
    })?;
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
