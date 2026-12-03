use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use autoschematic_core::{
    config::AutoschematicConfig,
    connector::{OutputMap, OutputMapFile},
    util::RON,
};
use git2::Repository;
use serde::Serialize;

pub const CONFIG: &str = "autoschematic.ron";
pub const TEXT_LIMIT: usize = 2 * 1024 * 1024;
pub const STARTERS: &[(&str, &str)] = &[
    ("k8s", "Kubernetes"),
    ("aws/s3", "AWS S3"),
    ("aws/route53", "AWS Route 53"),
    ("snowflake", "Snowflake"),
    ("github", "GitHub"),
];

fn starter_config(prefix: &str, selected: &[String]) -> Result<String> {
    if prefix != "/" {
        check_relative(Path::new(prefix))?;
        ensure!(
            !Path::new(prefix).starts_with(CONFIG),
            "The prefix intersects autoschematic.ron"
        );
    }
    ensure!(!selected.is_empty(), "Select at least one connector");
    let mut definitions = vec![];
    for (id, _) in STARTERS {
        if selected.iter().any(|s| s == id) {
            let package = id.replace('/', "-");
            definitions.push(format!("                Connector(shortname: \"{id}\", spec: Cargo(name: \"autoschematic-connector-{package}\")),"));
        }
    }
    ensure!(
        definitions.len() == selected.len(),
        "Unknown or repeated starter connector"
    );
    let config = format!(
        "AutoschematicConfig(\n    prefixes: {{\n        {}: Prefix(\n            connectors: [\n{}\n            ],\n        ),\n    }},\n)\n",
        serde_json::to_string(prefix)?,
        definitions.join("\n")
    );
    parse_config(&config)?;
    Ok(config)
}

#[derive(Serialize)]
pub struct Project {
    pub root: PathBuf,
    name: String,
    branch: String,
    prefixes: BTreeMap<String, Vec<String>>,
    #[serde(rename = "configError")]
    pub config_error: Option<String>,
}

pub fn open(root: &Path) -> Result<Project> {
    let root = root.canonicalize().context("Opening project folder")?;
    let repo = Repository::open(&root).context("Choose the root folder of a Git repository")?;
    ensure!(
        repo.workdir().and_then(|p| p.canonicalize().ok()).as_ref() == Some(&root),
        "Choose the root folder of a Git working tree"
    );
    let (cfg, config_error) = match config(&root) {
        Ok(cfg) => (cfg, None),
        Err(error) => (AutoschematicConfig::default(), Some(format!("{error:#}"))),
    };
    let head = repo.head();
    let branch = match head {
        Ok(ref head) if head.is_branch() => head.shorthand().unwrap_or_default().to_string(),
        Ok(ref head) => head
            .target()
            .map(|id| id.to_string()[..8].to_owned())
            .unwrap_or_default(),
        Err(_) => repo
            .find_reference("HEAD")
            .ok()
            .and_then(|r| {
                r.symbolic_target()
                    .and_then(|s| s.strip_prefix("refs/heads/"))
                    .map(str::to_owned)
            })
            .unwrap_or_default(),
    };
    Ok(Project {
        name: root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        root,
        branch,
        config_error,
        prefixes: cfg
            .prefixes
            .into_iter()
            .map(|(name, prefix)| {
                (
                    name,
                    prefix.connectors.into_iter().map(|c| c.shortname).collect(),
                )
            })
            .collect(),
    })
}

pub fn config(root: &Path) -> Result<AutoschematicConfig> {
    let body =
        read(root, Path::new(CONFIG)).context("Reading autoschematic.ron in the project root")?;
    parse_config(&body)
}

pub(crate) fn parse_config(body: &str) -> Result<AutoschematicConfig> {
    let cfg: AutoschematicConfig = RON.from_str(body).context("Parsing autoschematic.ron")?;
    // Core's load_autoschematic_config discovers its input from process cwd.
    // Keep Batik's selected working tree explicit, including linked Git worktrees.
    for prefix in cfg.prefixes.keys() {
        if prefix == "/" && cfg.prefixes.len() == 1 {
            continue;
        }
        ensure!(
            prefix.trim() == prefix,
            "Invalid whitespace in prefix {prefix:?}"
        );
        check_relative(Path::new(prefix)).with_context(|| format!("Invalid prefix {prefix:?}"))?;
        ensure!(
            !cfg.prefixes
                .keys()
                .any(|p| p != prefix && prefix.starts_with(p)),
            "Overlapping Autoschematic prefixes at {prefix}"
        );
    }
    Ok(cfg)
}

pub fn create(root: &Path, prefix: &str, selected: &[String]) -> Result<Project> {
    let config = starter_config(prefix, selected)?;
    ensure!(root.is_dir(), "Choose an empty folder for the new project");
    for item in root.read_dir()? {
        ensure!(
            item?.file_name() == ".git",
            "This folder already contains files. Choose an empty folder."
        );
    }
    if root.join(".git").try_exists()? {
        Repository::open(root).context("Opening existing Git repository")?;
    } else {
        Repository::init(root).context("Initializing Git repository")?;
    }
    write_new(root, Path::new(CONFIG), &config)?;
    if prefix != "/" {
        fs::create_dir_all(root.join(prefix))?;
    }
    open(root)
}

pub fn check_relative(path: &Path) -> Result<()> {
    ensure!(
        !path.as_os_str().is_empty()
            && path
                .components()
                .all(|c| matches!(c, Component::Normal(s) if s != ".git" && s != ".autoschematic")),
        "Invalid project path {}",
        path.display()
    );
    Ok(())
}

pub fn under_prefix(prefix: &str, address: &Path) -> Result<PathBuf> {
    check_relative(address)?;
    if prefix == "/" {
        return Ok(address.into());
    }
    check_relative(Path::new(prefix))?;
    Ok(Path::new(prefix).join(address))
}

// Resolve one component at a time so even a missing import destination cannot
// traverse a symlink in its parent chain.
fn resolve(root: &Path, rel: &Path) -> Result<PathBuf> {
    check_relative(rel)?;
    resolve_components(root, rel)
}

pub(crate) fn resolve_components(root: &Path, rel: &Path) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in rel.components() {
        path.push(part);
        match path.symlink_metadata() {
            Ok(m) => ensure!(!m.is_symlink(), "Symbolic link at {}", path.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}

#[derive(Serialize)]
pub struct Entry {
    name: String,
    path: PathBuf,
    directory: bool,
}

// Compaction only needs to know whether a directory branches. Stop after the
// second visible entry, even for directories with thousands of siblings.
pub fn only_folder(root: &Path, rel: &Path) -> Result<Option<String>> {
    let mut folder = None;
    for item in fs::read_dir(resolve(root, rel)?)? {
        let item = item?;
        let kind = item.file_type()?;
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if matches!(name, ".git" | ".autoschematic") || !(kind.is_dir() || kind.is_file()) {
            continue;
        }
        if folder.is_some() || !kind.is_dir() {
            return Ok(None);
        }
        folder = Some(name.to_owned());
    }
    Ok(folder)
}

pub fn children(root: &Path, rel: &Path) -> Result<Vec<Entry>> {
    let dir = if rel.as_os_str().is_empty() {
        root.into()
    } else {
        resolve(root, rel)?
    };
    let mut entries = Vec::new();
    for item in fs::read_dir(&dir).with_context(|| format!("Reading {}", dir.display()))? {
        let item = item?;
        let name = item.file_name();
        let Some(name) = name.to_str() else { continue };
        if matches!(name, ".git" | ".autoschematic") {
            continue;
        }
        let kind = item.file_type()?;
        if kind.is_dir() || kind.is_file() {
            entries.push(Entry {
                path: rel.join(name),
                name: name.into(),
                directory: kind.is_dir(),
            });
        }
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

pub fn read(root: &Path, rel: &Path) -> Result<String> {
    let path = resolve(root, rel)?;
    read_text(&path)
}

pub(crate) fn read_text(path: &Path) -> Result<String> {
    ensure!(fs::metadata(path)?.is_file(), "Select a regular file");
    let mut bytes = Vec::new();
    File::open(path)?
        .take(TEXT_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    text(bytes)
}

pub fn text(bytes: Vec<u8>) -> Result<String> {
    ensure!(
        bytes.len() <= TEXT_LIMIT,
        "This file exceeds the 2 MiB preview limit"
    );
    ensure!(!bytes.contains(&0), "This is a binary file");
    String::from_utf8(bytes).context("This file is not UTF-8 text")
}

pub fn local_copy(root: &Path, rel: &Path) -> Result<Option<String>> {
    if !resolve(root, rel)?.try_exists()? {
        return Ok(None);
    }
    read(root, rel).map(Some)
}

pub fn write_new(root: &Path, rel: &Path, content: &str) -> Result<()> {
    let path = resolve(root, rel)?;
    let parent = path.parent().context("Missing parent folder")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(content.as_bytes())?;
    tmp.persist_noclobber(&path).with_context(|| {
        format!(
            "Creating {} without replacing existing files",
            rel.display()
        )
    })?;
    Ok(())
}

pub fn import(
    root: &Path,
    prefix: &str,
    connector: &str,
    physical: &Path,
    target: &Path,
    content: &str,
    outputs: OutputMap,
) -> Result<()> {
    write_import(
        root,
        prefix,
        connector,
        physical,
        target,
        content.as_bytes(),
        outputs,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn write_import(
    root: &Path,
    prefix: &str,
    connector: &str,
    physical: &Path,
    target: &Path,
    content: &[u8],
    outputs: OutputMap,
    overwrite: bool,
) -> Result<()> {
    ensure!(
        target != Path::new(CONFIG),
        "Cannot import over project configuration"
    );
    let cfg = config(root)?;
    let scope = cfg
        .prefixes
        .get(prefix)
        .context("The prefix is no longer configured")?;
    ensure!(
        scope.connectors.iter().any(|c| c.shortname == connector),
        "The connector is no longer configured"
    );
    check_relative(physical)?;
    let address = if prefix == "/" {
        target
    } else {
        target.strip_prefix(prefix)?
    };
    check_relative(address)?;
    ensure!(
        !in_other_group_prefix(root, &cfg, prefix, physical)?,
        "Resource already belongs to another prefix in this resource group"
    );
    let definition = resolve(root, target)?;
    let mut files = vec![];
    if !outputs.is_empty() {
        let values = OutputMapFile::OutputMap(outputs);
        files.push((
            resolve_components(root, &output_path(prefix, address))?,
            serde_json::to_vec_pretty(&values)?,
        ));
        if address != physical {
            let pointer = OutputMapFile::PointerToVirtual(address.to_owned());
            files.push((
                resolve_components(root, &output_path(prefix, physical))?,
                serde_json::to_vec_pretty(&pointer)?,
            ));
        }
    }
    files.push((definition, content.to_vec()));
    // Validate and stage the entire resource before publishing its definition.
    let mut staged = Vec::new();
    for (path, data) in files {
        ensure!(
            !path.try_exists()? || overwrite && path.is_file(),
            "Already exists: {}",
            path.display()
        );
        let parent = path.parent().context("Missing parent directory")?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        let previous = if overwrite && path.try_exists()? {
            let backup = tempfile::NamedTempFile::new_in(parent)?;
            fs::copy(&path, backup.path())?;
            tmp.as_file()
                .set_permissions(path.metadata()?.permissions())?;
            Some(backup)
        } else {
            None
        };
        tmp.write_all(&data)?;
        staged.push((path, tmp, previous));
    }
    let mut published: Vec<(PathBuf, File, Option<tempfile::NamedTempFile>)> = vec![];
    for (path, tmp, backup) in staged {
        let result = if backup.is_some() {
            tmp.persist(&path)
        } else {
            tmp.persist_noclobber(&path)
        };
        match result {
            Ok(file) => published.push((path, file, backup)),
            Err(err) => {
                for (path, file, backup) in published.into_iter().rev() {
                    let handle = same_file::Handle::from_file(file)?;
                    if same_file::Handle::from_path(&path).is_ok_and(|current| current == handle) {
                        if let Some(backup) = backup {
                            backup.persist(path)?;
                        } else {
                            fs::remove_file(path)?;
                        }
                    }
                }
                return Err(err).with_context(|| format!("Importing {}", path.display()));
            }
        }
    }
    Ok(())
}

pub fn in_other_group_prefix(
    root: &Path,
    cfg: &AutoschematicConfig,
    prefix: &str,
    physical: &Path,
) -> Result<bool> {
    if let Some(group) = &cfg.prefixes[prefix].resource_group {
        for (other, p) in &cfg.prefixes {
            if other != prefix
                && p.resource_group.as_ref() == Some(group)
                && (root.join(under_prefix(other, physical)?).try_exists()?
                    || root.join(output_path(other, physical)).try_exists()?)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn output_path(prefix: &str, address: &Path) -> PathBuf {
    OutputMapFile::path(Path::new(if prefix == "/" { "" } else { prefix }), address)
}

pub fn save(root: &Path, rel: &Path, original: &str, content: &str) -> Result<()> {
    ensure!(
        content.len() <= TEXT_LIMIT,
        "File exceeds the 2 MiB editor limit"
    );
    if rel == Path::new(CONFIG) {
        parse_config(content)?;
    }
    let path = resolve(root, rel)?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Missing parent folder")?)?;
    tmp.as_file()
        .set_permissions(path.metadata()?.permissions())?;
    tmp.write_all(content.as_bytes())?;
    if read(root, rel)? != original {
        bail!("The file changed on disk. Copy your edits before reopening it.");
    }
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn compact_folders_stop_at_files_and_sibling_directories() -> Result<()> {
        let root = tempdir()?;
        let chain = Path::new("one/two/three");
        fs::create_dir_all(root.path().join(chain))?;
        assert_eq!(
            only_folder(root.path(), Path::new("one"))?.as_deref(),
            Some("two")
        );
        fs::write(root.path().join("one/README"), "project")?;
        assert_eq!(only_folder(root.path(), Path::new("one"))?, None);
        fs::create_dir(root.path().join("one/two/other"))?;
        assert_eq!(only_folder(root.path(), Path::new("one/two"))?, None);
        Ok(())
    }

    #[test]
    fn new_project_opens_with_kubernetes_configured() -> Result<()> {
        let dir = tempdir()?;
        let project = create(dir.path(), "infra", &["k8s".into()])?;
        assert_eq!(project.prefixes["infra"], ["k8s"]);
        assert!(dir.path().join(".git").is_dir());
        assert!(create(dir.path(), "infra", &["k8s".into()]).is_err());
        assert_eq!(
            read(dir.path(), Path::new(CONFIG))?,
            starter_config("infra", &["k8s".into()])?
        );
        Ok(())
    }

    #[test]
    fn broken_config_keeps_the_project_open_and_recovers_after_correction() -> Result<()> {
        let dir = tempdir()?;
        create(dir.path(), "infra", &["k8s".into()])?;
        fs::write(
            dir.path().join(CONFIG),
            "AutoschematicConfig(prefixes: broken)",
        )?;
        let broken = open(dir.path())?;
        assert_eq!(broken.root, dir.path().canonicalize()?);
        assert!(broken.prefixes.is_empty());
        assert!(
            broken
                .config_error
                .as_deref()
                .unwrap()
                .contains("Parsing autoschematic.ron")
        );
        assert_eq!(
            read(dir.path(), Path::new(CONFIG))?,
            "AutoschematicConfig(prefixes: broken)"
        );
        fs::write(
            dir.path().join(CONFIG),
            starter_config("infra", &["k8s".into()])?,
        )?;
        let recovered = open(dir.path())?;
        assert!(recovered.config_error.is_none());
        assert_eq!(recovered.prefixes["infra"], ["k8s"]);
        Ok(())
    }

    #[test]
    fn root_and_nested_prefixes_keep_the_resource_inside_the_repo() -> Result<()> {
        let addr = Path::new("k8s/default/ns/qa/ns.yaml");
        assert_eq!(under_prefix("/", addr)?, addr);
        assert_eq!(
            under_prefix("team/qa", addr)?,
            Path::new("team/qa").join(addr)
        );
        for invalid in ["/etc/passwd", "../sibling", ".git/config"] {
            assert!(under_prefix("/", Path::new(invalid)).is_err());
        }
        Ok(())
    }

    #[test]
    fn invalid_config_and_external_edits_survive_a_save_attempt() -> Result<()> {
        let dir = tempdir()?;
        create(dir.path(), "infra", &["k8s".into()])?;
        let config = Path::new(CONFIG);
        let invalid =
            starter_config("infra", &["k8s".into()])?.replace("\"infra\"", "\"/elsewhere\"");
        assert!(
            save(
                dir.path(),
                config,
                &starter_config("infra", &["k8s".into()])?,
                &invalid
            )
            .is_err()
        );
        assert_eq!(
            read(dir.path(), config)?,
            starter_config("infra", &["k8s".into()])?
        );
        fs::write(dir.path().join(config), "edited outside Batik")?;
        assert!(
            save(
                dir.path(),
                config,
                &starter_config("infra", &["k8s".into()])?,
                &starter_config("infra", &["k8s".into()])?
            )
            .is_err()
        );
        assert_eq!(read(dir.path(), config)?, "edited outside Batik");
        Ok(())
    }

    #[test]
    fn import_respects_resource_groups_and_concurrent_file_creation() -> Result<()> {
        let dir = tempdir()?;
        create(dir.path(), "infra", &["k8s".into()])?;
        let scope = r#"Prefix(resource_group: "shared", connectors: [Connector(
            shortname: "k8s", spec: Cargo(name: "autoschematic-connector-k8s")
        )])"#;
        fs::write(
            dir.path().join(CONFIG),
            format!("AutoschematicConfig(prefixes: {{\"a\": {scope}, \"b\": {scope}}})"),
        )?;
        let physical = Path::new("k8s/default/ns/test/ns.yaml");
        let a = under_prefix("a", physical)?;
        let b = under_prefix("b", physical)?;
        import(
            dir.path(),
            "a",
            "k8s",
            physical,
            &a,
            "original",
            OutputMap::new(),
        )?;
        assert!(
            import(
                dir.path(),
                "b",
                "k8s",
                physical,
                &b,
                "duplicate",
                OutputMap::new()
            )
            .is_err()
        );
        assert!(
            import(
                dir.path(),
                "a",
                "k8s",
                physical,
                &a,
                "replace",
                OutputMap::new()
            )
            .is_err()
        );
        assert_eq!(read(dir.path(), &a)?, "original");
        assert!(!dir.path().join(b).exists());
        Ok(())
    }

    #[test]
    fn multi_connector_project_and_mapped_import_are_reopenable() -> Result<()> {
        let dir = tempdir()?;
        let project = create(dir.path(), "prod", &["github".into(), "aws/s3".into()])?;
        assert_eq!(project.prefixes["prod"], ["aws/s3", "github"]);
        let physical = Path::new("service/id/123.ron");
        let virtual_path = Path::new("service/name/main.ron");
        let target = Path::new("prod").join(virtual_path);
        let map = OutputMap::from([("id".into(), "123".into())]);
        import(
            dir.path(),
            "prod",
            "github",
            physical,
            &target,
            "definition",
            map.clone(),
        )?;
        let map_file = dir.path().join(output_path("prod", virtual_path));
        let ptr_file = dir.path().join(output_path("prod", physical));
        assert!(
            matches!(serde_json::from_slice::<OutputMapFile>(&fs::read(map_file)?)?, OutputMapFile::OutputMap(m) if m == map)
        );
        assert!(
            matches!(serde_json::from_slice::<OutputMapFile>(&fs::read(&ptr_file)?)?, OutputMapFile::PointerToVirtual(p) if p == virtual_path)
        );
        let second = Path::new("prod/service/name/other.ron");
        assert!(
            import(
                dir.path(),
                "prod",
                "github",
                physical,
                second,
                "second",
                map
            )
            .is_err()
        );
        assert!(!dir.path().join(second).exists());
        assert!(
            !dir.path()
                .join(output_path("prod", Path::new("service/name/other.ron")))
                .exists()
        );
        assert!(output_path("/", physical).starts_with(".autoschematic"));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn scoped_import_replaces_existing_definitions_and_output_maps() -> Result<()> {
        let dir = tempdir()?;
        create(dir.path(), "/", &["k8s".into()])?;
        let address = Path::new("k8s/named.ron");
        let physical = Path::new("k8s/123.ron");
        for value in ["before", "after"] {
            write_import(
                dir.path(),
                "/",
                "k8s",
                physical,
                address,
                value.as_bytes(),
                [(String::from("id"), String::from(value))]
                    .into_iter()
                    .collect(),
                true,
            )?;
        }
        assert_eq!(read(dir.path(), address)?, "after");
        let outputs = fs::read_to_string(dir.path().join(output_path("/", address)))?;
        assert!(outputs.contains("after"));
        assert!(!outputs.contains("before"));
        assert!(dir.path().join(output_path("/", physical)).is_file());
        Ok(())
    }

    #[test]
    fn import_cannot_write_through_a_link_in_the_prefix() -> Result<()> {
        let project = tempdir()?;
        let outside = tempdir()?;
        std::os::unix::fs::symlink(outside.path(), project.path().join("linked"))?;
        assert!(write_new(project.path(), Path::new("linked/nested/pod.yaml"), "pod").is_err());
        assert!(!outside.path().join("nested").exists());
        Ok(())
    }
}
