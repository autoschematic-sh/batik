use std::{collections::BTreeMap, path::Path, sync::LazyLock};

use anyhow::{Context, Result, bail, ensure};
use autoschematic_core::{
    config::{Connector, Spec},
    util::RON,
};
use ron::value::RawValue;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::project::{self, CONFIG};

// Package metadata distributed by https://autoschematic.sh/catalogue/.
// Keep an offline copy so configuring a repository never requires a network request.
#[derive(Deserialize)]
pub struct Package {
    package: String,
    version: String,
    protocol: String,
}

pub static CATALOGUE: LazyLock<BTreeMap<String, Package>> =
    LazyLock::new(|| serde_json::from_str(include_str!("catalogue.json")).expect("catalogue data"));

#[derive(Deserialize)]
#[serde(rename = "AutoschematicConfig")]
struct ConfigSource<'a> {
    #[serde(borrow)]
    prefixes: &'a RawValue,
}

#[derive(Deserialize)]
#[serde(rename = "Prefix")]
struct PrefixSource<'a> {
    #[serde(borrow)]
    connectors: &'a RawValue,
}

// Borrow the exact RON spans. Editing one list entry must preserve comments,
// custom specs and ordering everywhere else in the user's configuration.
fn offset(source: &str, part: &str) -> usize {
    part.as_ptr() as usize - source.as_ptr() as usize
}

fn insert(source: &str, collection: &RawValue, entry: &str) -> String {
    let container = collection.trim().get_ron();
    let start = offset(source, container) + 1;
    let line = source[..start].rsplit('\n').next().unwrap_or("");
    let indent: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let mut result = source.to_owned();
    result.insert_str(start, &format!("\n{indent}    {entry},"));
    result
}

fn remove(source: &str, first: &RawValue, last: &RawValue) -> Result<String> {
    let start = offset(source, first.trim().get_ron());
    let last = last.trim().get_ron();
    let end = offset(source, last) + last.len();
    let rest = ron::Deserializer::from_str(&source[end..])?.remainder();
    let mut result = source.to_owned();
    if rest.starts_with(',') {
        result.remove(offset(source, rest));
    }
    result.replace_range(start..end, "");
    Ok(result)
}

fn edit(source: &str, action: &str, prefix: &str, name: &str) -> Result<String> {
    let fields: ConfigSource = RON.from_str(source)?;
    let prefixes: BTreeMap<&RawValue, &RawValue> = RON.from_str(fields.prefixes.get_ron())?;
    let selected = prefixes.into_iter().find(|(key, _)| {
        RON.from_str::<String>(key.get_ron())
            .is_ok_and(|p| p == prefix)
    });
    if action == "addPrefix" {
        ensure!(selected.is_none(), "This prefix already exists");
        let entry = format!("{}: Prefix(connectors: [])", ron::to_string(prefix)?);
        return Ok(insert(source, fields.prefixes, &entry));
    }
    let (key, definition) = selected.context("Unknown prefix")?;
    if action == "removePrefix" {
        return remove(source, key, definition);
    }
    let fields: PrefixSource = RON.from_str(definition.get_ron())?;
    let connectors: Vec<&RawValue> = RON.from_str(fields.connectors.get_ron())?;
    let existing = connectors.into_iter().find(|value| {
        RON.from_str::<Connector>(value.get_ron())
            .is_ok_and(|c| c.shortname == name)
    });
    match action {
        "addConnector" => {
            ensure!(existing.is_none(), "Already configured");
            let package = CATALOGUE.get(name).context("Unknown catalogue entry")?;
            let protocol = match package.protocol.as_str() {
                "binary-grpc" => ", protocol: Grpc",
                "binary-tarpc" => "",
                _ => bail!("Unsupported catalogue protocol"),
            };
            let entry = format!(
                "Connector(shortname: {}, spec: Cargo(name: {}, version: {}{protocol}))",
                ron::to_string(name)?,
                ron::to_string(&package.package)?,
                ron::to_string(&package.version)?
            );
            Ok(insert(source, fields.connectors, &entry))
        }
        "removeConnector" => {
            let value = existing.context("Unknown connector")?;
            remove(source, value, value)
        }
        _ => bail!("Unknown configuration change"),
    }
}

pub fn change(root: &Path, action: &str, prefix: &str, name: &str) -> Result<project::Project> {
    let original = project::read(root, Path::new(CONFIG))?;
    project::parse_config(&original)?;
    let content = edit(&original, action, prefix, name)?;
    project::parse_config(&content)?;
    if action == "addPrefix" && prefix != "/" {
        project::check_relative(Path::new(prefix))?;
        ensure!(
            !Path::new(prefix).starts_with(CONFIG),
            "The prefix intersects autoschematic.ron"
        );
        std::fs::create_dir_all(project::resolve_components(root, Path::new(prefix))?)?;
    }
    project::save(root, Path::new(CONFIG), &original, &content)?;
    project::open(root)
}

// Resolve relative commands in the worker's project cwd, just as the connector host does.
fn available(spec: &Spec) -> bool {
    let executable = |p: &Path| {
        p.metadata().is_ok_and(|m| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                m.is_file()
            }
        })
    };
    if let Spec::Pip {
        name,
        binary: None,
        module,
        ..
    } = spec
    {
        return std::process::Command::new("python")
            .args([
                "-c",
                "import importlib.util,sys;sys.exit(importlib.util.find_spec(sys.argv[1]) is None)",
                module.as_ref().unwrap_or(name),
            ])
            .output()
            .is_ok_and(|o| o.status.success());
    }
    let Ok(command) = spec.command() else {
        return false;
    };
    if command.binary.components().count() > 1 {
        return executable(&command.binary);
    }
    std::env::var_os("PATH").is_some_and(|dirs| {
        std::env::split_paths(&dirs).any(|dir| executable(&dir.join(&command.binary)))
    })
}

pub fn installations(config: &autoschematic_core::config::AutoschematicConfig) -> Value {
    let mut rows = BTreeMap::new();
    for (prefix, definition) in &config.prefixes {
        let mut entries = BTreeMap::new();
        for connector in &definition.connectors {
            entries.insert(
                &connector.shortname,
                json!({"installed":available(&connector.spec),
                "installable":matches!(connector.spec, Spec::Cargo{..} | Spec::Pip{..})}),
            );
        }
        rows.insert(prefix, entries);
    }
    json!(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_edits_preserve_unrelated_source_and_protocols() -> Result<()> {
        let source = r#"// keep this comment
AutoschematicConfig(prefixes: {
    "dev": Prefix(env: { "PROFILE": "test" }, connectors: [
        // local development
        Connector(shortname: "x", spec: Binary(path: "./x")) /* trailing */
    ]),
})"#;
        let added = edit(source, "addConnector", "dev", "bundle-jinja")?;
        let cfg = project::parse_config(&added)?;
        assert_eq!(cfg.prefixes["dev"].connectors.len(), 2);
        assert!(added.contains("autoschematic-bundle-jinja"));
        assert!(added.contains("protocol: Grpc"));
        assert!(added.contains("// local development"));
        let removed = edit(&added, "removeConnector", "dev", "bundle-jinja")?;
        assert_eq!(
            project::parse_config(&removed)?,
            project::parse_config(source)?
        );
        let added = edit(source, "addPrefix", "region/prod", "")?;
        let removed = edit(&added, "removePrefix", "dev", "")?;
        assert!(
            project::parse_config(&removed)?
                .prefixes
                .contains_key("region/prod")
        );
        assert!(removed.starts_with("// keep this comment"));
        Ok(())
    }
}
