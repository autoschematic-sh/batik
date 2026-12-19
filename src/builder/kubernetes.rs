use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use autoschematic_core::util::parse_env_file;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{map, project};

#[derive(Default, Deserialize)]
struct Config {
    #[serde(default)]
    contexts: Vec<Named>,
    #[serde(rename = "current-context")]
    current: Option<String>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

struct Contexts {
    names: BTreeSet<String>,
    current: Option<String>,
    sources: Vec<PathBuf>,
    override_file: Option<PathBuf>,
}

fn directory(prefix: &str) -> PathBuf {
    Path::new(if prefix == "/" { "" } else { prefix }).join(".batik/kube-contexts")
}

fn contexts(root: &Path, prefix: &str) -> Result<Contexts> {
    let project = project::config(root)?;
    let group = project.prefixes.get(prefix).context("Unknown prefix")?;
    let connector = group
        .connectors
        .iter()
        .find(|c| c.shortname == "k8s")
        .context("Configure the k8s connector in this prefix first")?;
    let mut config = None;
    for (env_file, env) in [
        (&group.env_file, &group.env),
        (&connector.env_file, &connector.env),
    ] {
        if let Some(file) = env_file
            && let Some(value) =
                parse_env_file(&fs::read_to_string(root.join(file))?).remove("KUBECONFIG")
        {
            config = Some(value);
        }
        if let Some(value) = env.get("KUBECONFIG") {
            config = Some(value.clone());
        }
    }
    let configured = match config {
        Some(ref value) if value.starts_with("env://") => env::var_os(&value[6..]),
        Some(value) => Some(value.into()),
        None => env::var_os("KUBECONFIG"),
    };
    let mut sources: Vec<PathBuf> = configured
        .as_ref()
        .map(|v| {
            env::split_paths(v)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default();
    if sources.is_empty() {
        sources.push(
            env::home_dir()
                .context("Missing home directory")?
                .join(".kube/config"),
        );
    }
    let mut result = Contexts {
        names: BTreeSet::new(),
        current: None,
        sources: vec![],
        override_file: None,
    };
    for source in sources {
        let path = root.join(&source);
        ensure!(
            fs::metadata(&path)
                .with_context(|| format!("Opening kubeconfig {}", path.display()))?
                .len()
                <= 16 * 1024 * 1024,
            "Kubeconfig exceeds 16 MiB"
        );
        let text = fs::read_to_string(&path)?;
        // Deserialize only names. Diagnostics for a full kubeconfig can contain credential material.
        let configs: Vec<Config> = serde_saphyr::from_multiple(&text)
            .map_err(|_| anyhow::anyhow!("Could not read contexts in {}", path.display()))?;
        for config in configs {
            if result.current.is_none() {
                result.current = config.current.filter(|s| !s.is_empty());
            }
            result
                .names
                .extend(config.contexts.into_iter().map(|c| c.name));
        }
        if source.parent() == Some(directory(prefix).as_path()) {
            result.override_file = Some(source);
        } else {
            result.sources.push(source);
        }
    }
    Ok(result)
}

pub fn list(root: &Path, prefix: &str) -> Result<Value> {
    let c = contexts(root, prefix)?;
    Ok(
        json!({"contexts":c.names,"current":c.current,"sources":c.sources,"overridden":c.override_file.is_some()}),
    )
}

pub fn select(root: &Path, prefix: &str, value: Option<&str>) -> Result<()> {
    let mut c = contexts(root, prefix)?;
    if let Some(name) = value {
        ensure!(
            c.names.contains(name),
            "Choose a context returned by kube_contexts"
        );
        // kube merges KUBECONFIG left to right. This file holds only the selected name.
        let overlay = directory(prefix).join(format!("{}.json", map::stamp(name)?));
        let body = json!({"apiVersion":"v1","kind":"Config","current-context":name}).to_string();
        match project::local_copy(root, &overlay)? {
            Some(prior) => ensure!(
                prior == body,
                "The managed Kubernetes context file changed on disk"
            ),
            None => project::write_new(root, &overlay, &body)?,
        }
        c.sources.insert(0, overlay);
    } else if c.override_file.is_none() {
        return Ok(());
    }
    let joined = env::join_paths(c.sources)?;
    super::set_connector_env(
        root,
        prefix,
        "k8s",
        "KUBECONFIG",
        Some(
            joined
                .to_str()
                .context("Kubeconfig reference is not UTF-8")?,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tool::ConnectorOption;

    #[test]
    fn context_selection_uses_existing_sources_without_copying_clusters_or_users() -> Result<()> {
        let temp = tempfile::tempdir()?;
        project::create(temp.path(), "dev", &["k8s".into()])?;
        let kube = "apiVersion: v1\nkind: Config\ncurrent-context: one\ncontexts:\n- name: one\n- name: two\nusers:\n- name: fixture-user\n";
        fs::write(temp.path().join("fixture-kube"), kube)?;
        super::super::set_connector_env(
            temp.path(),
            "dev",
            "k8s",
            "KUBECONFIG",
            Some("fixture-kube"),
        )?;
        assert_eq!(list(temp.path(), "dev")?["contexts"], json!(["one", "two"]));
        assert!(select(temp.path(), "dev", Some("unknown")).is_err());
        super::super::set_connector_option(
            temp.path(),
            "dev",
            "k8s",
            ConnectorOption::KubeContext,
            Some("two"),
        )?;
        let actual = list(temp.path(), "dev")?;
        assert_eq!(actual["current"], "two");
        assert_eq!(actual["sources"], json!(["fixture-kube"]));
        let entry = fs::read_dir(temp.path().join(directory("dev")))?
            .next()
            .unwrap()?;
        assert!(!fs::read_to_string(entry.path())?.contains("fixture-user"));
        assert_eq!(fs::read_to_string(temp.path().join("fixture-kube"))?, kube);
        select(temp.path(), "dev", None)?;
        assert_eq!(list(temp.path(), "dev")?["current"], "one");
        Ok(())
    }
}
