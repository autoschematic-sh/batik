mod kubernetes;
pub use kubernetes::list as kube_contexts;

use std::{collections::BTreeMap, path::Path, sync::LazyLock};

use anyhow::{Context, Result, bail, ensure};
use autoschematic_core::{
    config::{Connector, Spec},
    util::RON,
};
use ron::value::RawValue;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::{
    agent::tool::{ConnectorOption, PrefixOption},
    project::{self, CONFIG},
};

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
    #[serde(borrow, default, deserialize_with = "raw_field")]
    description: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "raw_field")]
    resource_group: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename = "Connector")]
struct ConnectorSource<'a> {
    #[serde(borrow, default, deserialize_with = "raw_field")]
    env: Option<&'a RawValue>,
}

fn raw_field<'de, D: Deserializer<'de>>(d: D) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(d).map(Some)
}

// Borrow the exact RON spans. Editing one list entry must preserve comments,
// custom specs and ordering everywhere else in the user's configuration.
fn offset(source: &str, part: &str) -> usize {
    part.as_ptr() as usize - source.as_ptr() as usize
}

fn insert(source: &str, collection: &RawValue, entry: &str) -> String {
    let container = collection.trim().get_ron();
    insert_at(source, offset(source, container) + 1, entry)
}

fn insert_at(source: &str, start: usize, entry: &str) -> String {
    let line = source[..start].rsplit('\n').next().unwrap_or("");
    let indent: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let mut result = source.to_owned();
    result.insert_str(start, &format!("\n{indent}    {entry},"));
    result
}

fn set_field(
    source: &str,
    record: &RawValue,
    field: &str,
    existing: Option<&RawValue>,
    value: &str,
) -> Result<String> {
    if let Some(existing) = existing {
        let span = existing.trim().get_ron();
        let start = offset(source, span);
        let mut result = source.to_owned();
        result.replace_range(start..start + span.len(), value);
        return Ok(result);
    }
    let record = record.trim().get_ron();
    let start = offset(source, record) + record.find('(').context("Missing RON fields")? + 1;
    Ok(insert_at(source, start, &format!("{field}: {value}")))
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

pub fn copy_connector(root: &Path, prefix: &str, name: &str, from: &str) -> Result<()> {
    update_prefix(root, prefix, |source, _, fields| {
        let config = project::parse_config(source)?;
        let origin = config
            .prefixes
            .get(from)
            .and_then(|p| p.connectors.iter().find(|c| c.shortname == name))
            .context("Missing source connector")?;
        ensure!(
            !config.prefixes[prefix]
                .connectors
                .iter()
                .any(|c| c.shortname == name),
            "Connector already configured"
        );
        let entry = format!(
            "Connector(shortname: {}, spec: {})",
            ron::to_string(&origin.shortname)?,
            ron::to_string(&origin.spec)?
        );
        Ok(insert(source, fields.connectors, &entry))
    })
}

pub fn set_prefix_option(
    root: &Path,
    prefix: &str,
    option: PrefixOption,
    value: Option<&str>,
) -> Result<()> {
    update_prefix(root, prefix, |source, record, fields| {
        let (name, existing) = match option {
            PrefixOption::Description => ("description", fields.description),
            PrefixOption::ResourceGroup => ("resource_group", fields.resource_group),
        };
        if value.is_none() && existing.is_none() {
            return Ok(source.to_owned());
        }
        set_field(source, record, name, existing, &ron::to_string(&value)?)
    })
}

pub fn set_connector_option(
    root: &Path,
    prefix: &str,
    name: &str,
    option: ConnectorOption,
    value: Option<&str>,
) -> Result<()> {
    if matches!(option, ConnectorOption::KubeContext) {
        ensure!(
            name == "k8s",
            "Kubernetes contexts require the k8s connector"
        );
        return kubernetes::select(root, prefix, value);
    }
    ensure!(
        name.starts_with("aws/") && CATALOGUE.contains_key(name),
        "This option requires an AWS catalogue connector"
    );
    ensure!(
        value.is_none_or(|s| !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))),
        "Use an existing AWS profile name or an AWS region"
    );
    let key = match option {
        ConnectorOption::AwsProfile => "AWS_PROFILE",
        ConnectorOption::AwsRegion => "AWS_REGION",
        ConnectorOption::KubeContext => unreachable!(),
    };
    set_connector_env(root, prefix, name, key, value)
}

fn set_connector_env(
    root: &Path,
    prefix: &str,
    name: &str,
    key: &str,
    value: Option<&str>,
) -> Result<()> {
    update_prefix(root, prefix, |source, _, fields| {
        let connectors: Vec<&RawValue> = RON.from_str(fields.connectors.get_ron())?;
        let record = connectors
            .into_iter()
            .find(|record| {
                RON.from_str::<Connector>(record.get_ron())
                    .is_ok_and(|connector| connector.shortname == name)
            })
            .context("Unknown connector")?;
        let fields: ConnectorSource = RON.from_str(record.get_ron())?;
        if let Some(env) = fields.env {
            let entries: BTreeMap<&RawValue, &RawValue> = RON.from_str(env.get_ron())?;
            let existing = entries.into_iter().find(|(entry, _)| {
                RON.from_str::<String>(entry.get_ron())
                    .is_ok_and(|s| s == key)
            });
            return match (existing, value) {
                (Some((_, old)), Some(value)) => {
                    set_field(source, record, "env", Some(old), &ron::to_string(value)?)
                }
                (Some((entry, old)), None) => remove(source, entry, old),
                (None, Some(value)) => Ok(insert(
                    source,
                    env,
                    &format!("{}: {}", ron::to_string(key)?, ron::to_string(value)?),
                )),
                (None, None) => Ok(source.to_owned()),
            };
        }
        match value {
            Some(value) => set_field(
                source,
                record,
                "env",
                None,
                &ron::to_string(&BTreeMap::from([(key, value)]))?,
            ),
            None => Ok(source.to_owned()),
        }
    })
}

fn update_prefix(
    root: &Path,
    prefix: &str,
    update: impl FnOnce(&str, &RawValue, PrefixSource<'_>) -> Result<String>,
) -> Result<()> {
    let path = Path::new(CONFIG);
    let source = project::read(root, path)?;
    project::parse_config(&source)?;
    let fields: ConfigSource = RON.from_str(&source)?;
    let prefixes: BTreeMap<&RawValue, &RawValue> = RON.from_str(fields.prefixes.get_ron())?;
    let (_, record) = prefixes
        .into_iter()
        .find(|(key, _)| {
            RON.from_str::<String>(key.get_ron())
                .is_ok_and(|key| key == prefix)
        })
        .context("Unknown prefix")?;
    let content = update(&source, record, RON.from_str(record.get_ron())?)?;
    if source != content {
        project::save(root, path, &source, &content)?;
    }
    Ok(())
}

pub fn catalogue_package(connector: &Connector) -> Result<(&'static str, &'static str)> {
    let package = CATALOGUE
        .get(&connector.shortname)
        .context("Unknown catalogue connector")?;
    ensure!(
        matches!(&connector.spec, Spec::Cargo { name, version, binary: None, git: None, features: None, .. }
        if name == &package.package && version.as_ref().is_none_or(|v| v == &package.version)),
        "The configured package differs from the Batik catalogue"
    );
    Ok((&package.package, &package.version))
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

    #[test]
    fn agent_settings_preserve_other_connector_environment_and_comments() -> Result<()> {
        let dir = tempfile::tempdir()?;
        project::create(dir.path(), "dev", &["aws/s3".into()])?;
        let path = dir.path().join(CONFIG);
        let original = std::fs::read_to_string(&path)?.replace(
            "Prefix(",
            "Prefix(description: None, // preserve this comment\n",
        );
        std::fs::write(&path, original)?;
        set_prefix_option(
            dir.path(),
            "dev",
            PrefixOption::Description,
            Some("Planning"),
        )?;
        set_connector_option(
            dir.path(),
            "dev",
            "aws/s3",
            ConnectorOption::AwsProfile,
            Some("development"),
        )?;
        set_connector_option(
            dir.path(),
            "dev",
            "aws/s3",
            ConnectorOption::AwsRegion,
            Some("eu-west-1"),
        )?;
        set_connector_option(
            dir.path(),
            "dev",
            "aws/s3",
            ConnectorOption::AwsProfile,
            None,
        )?;
        let cfg = project::config(dir.path())?;
        let prefix = &cfg.prefixes["dev"];
        assert_eq!(prefix.description.as_deref(), Some("Planning"));
        assert_eq!(
            prefix.connectors[0].env,
            [("AWS_REGION".into(), "eu-west-1".into())].into()
        );
        assert!(std::fs::read_to_string(path)?.contains("// preserve this comment"));
        Ok(())
    }
}
