mod fields;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use autoschematic_core::{
    connector::{OutputMap, OutputMapFile},
    template::OUTREF_REGEX,
};
use git2::{FileMode, ObjectType, Oid, Repository, Status, StatusOptions, StatusShow};
use serde::Serialize;
use walkdir::WalkDir;

use crate::project;

#[derive(Default, Serialize)]
pub struct ResourceMap {
    nodes: Vec<Resource>,
    links: Vec<Link>,
    groups: Vec<Vec<usize>>,
    isolated: Vec<usize>,
    issues: Vec<String>,
}

#[derive(Default, Serialize)]
struct Resource {
    path: String,
    prefix: String,
    stamp: Option<String>,
    outputs: Vec<String>,
    inputs: Vec<usize>,
    consumers: Vec<usize>,
    notes: Vec<Note>,
}

#[derive(Serialize)]
struct Note {
    field: String,
    line: Option<usize>,
    message: String,
}

#[derive(Serialize)]
struct Link {
    producer: usize,
    consumer: usize,
    key: String,
    field: String,
    line: Option<usize>,
    declared: bool,
    recorded: bool,
    evidence: String,
}

pub fn stamp(text: &str) -> Result<String> {
    Ok(Oid::hash_object(ObjectType::Blob, text.as_bytes())?.to_string())
}

fn running(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Scan cancelled");
    Ok(())
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn resource_path(prefix: &str, address: &Path) -> Result<String> {
    let path = project::under_prefix(prefix, address)?;
    // Git supplies normalized paths. A connector address may contain an
    // interior "." or repeated separator and still name the same resource.
    Ok(path
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned())
}

fn definitions(
    repo: &Repository,
    prefixes: &[String],
    cancel: &AtomicBool,
) -> Result<BTreeMap<String, String>> {
    running(cancel)?;
    let mut files = BTreeMap::new();
    if prefixes.is_empty() {
        return Ok(files);
    }
    let mut options = StatusOptions::new();
    options
        .show(StatusShow::Workdir)
        .include_unmodified(true)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .exclude_submodules(true)
        .no_refresh(true)
        .disable_pathspec_match(true);
    for prefix in prefixes.iter().filter(|p| *p != "/") {
        ensure!(!prefix.contains('\0'), "Invalid prefix {prefix:?}");
        options.pathspec(prefix.as_str());
    }
    for entry in repo.statuses(Some(&mut options))?.iter() {
        running(cancel)?;
        let Some(name) = entry.path() else { continue };
        let path = Path::new(name);
        if entry.status().contains(Status::WT_DELETED)
            || entry.index_to_workdir().is_some_and(|delta| {
                matches!(
                    delta.new_file().mode(),
                    FileMode::Link | FileMode::Commit | FileMode::Tree
                )
            })
            || name == project::CONFIG
            || project::check_relative(path).is_err()
            || !matches!(extension(path).as_str(), "ron" | "json" | "yaml" | "yml")
        {
            continue;
        }
        if let Some(prefix) = prefixes.iter().find(|p| *p == "/" || path.starts_with(p)) {
            files.insert(name.to_owned(), prefix.clone());
        }
    }
    Ok(files)
}

#[derive(Default)]
struct Outputs {
    maps: BTreeMap<String, OutputMap>,
    aliases: HashMap<String, String>,
}

impl Outputs {
    fn load(
        &mut self,
        root: &Path,
        prefix: &str,
        resources: &mut BTreeMap<String, String>,
        issues: &mut Vec<String>,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let mut base = PathBuf::from(".autoschematic");
        if prefix != "/" {
            base.push(prefix);
        }
        let dir = project::resolve_components(root, &base)?;
        if !dir.try_exists()? {
            return Ok(());
        }
        for entry in WalkDir::new(&dir).follow_root_links(false) {
            running(cancel)?;
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    issues.push(err.to_string());
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry.path().strip_prefix(&dir)?;
            let Some(address) = rel.to_str().and_then(|p| p.strip_suffix(".out.json")) else {
                continue;
            };
            let Ok(path) = resource_path(prefix, Path::new(address)) else {
                continue;
            };
            let read = || -> Result<OutputMapFile> {
                let safe = project::resolve_components(root, &base.join(rel))?;
                Ok(serde_json::from_str(&project::read_text(&safe)?)?)
            };
            match read() {
                Ok(OutputMapFile::OutputMap(map)) => {
                    resources.insert(path.clone(), prefix.to_owned());
                    self.maps.insert(path, map);
                }
                Ok(OutputMapFile::PointerToVirtual(target)) => {
                    match resource_path(prefix, &target) {
                        Ok(target) => {
                            self.aliases.insert(path, target);
                        }
                        Err(err) => issues.push(format!("{} · {err}", base.join(rel).display())),
                    }
                }
                Err(err) => issues.push(format!("{} · {err}", base.join(rel).display())),
            }
        }
        Ok(())
    }

    fn resolve(&self, mut path: String) -> Option<String> {
        let mut seen = HashSet::new();
        while let Some(target) = self.aliases.get(&path) {
            if !seen.insert(path) {
                return None;
            }
            path = target.clone();
        }
        Some(path)
    }
}

struct Index<'a> {
    ids: HashMap<String, usize>,
    outputs: &'a Outputs,
    // A literal must identify a single output across the entire project.
    values: HashMap<&'a str, Vec<(usize, &'a str)>>,
}

impl<'a> Index<'a> {
    fn new(nodes: &[Resource], outputs: &'a Outputs) -> Self {
        let ids: HashMap<_, _> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.path.clone(), i))
            .collect();
        let mut values = HashMap::<&str, Vec<(usize, &str)>>::new();
        for (path, outputs) in &outputs.maps {
            for (key, value) in outputs {
                if !value.trim().is_empty() {
                    values.entry(value).or_default().push((ids[path], key));
                }
            }
        }
        for candidates in values.values_mut() {
            candidates.sort_unstable()
        }
        Self {
            ids,
            values,
            outputs,
        }
    }

    fn match_field(
        &self,
        graph: &mut ResourceMap,
        consumer: usize,
        field: &str,
        value: &str,
        line: Option<usize>,
    ) {
        let mut declared = false;
        for reference in OUTREF_REGEX.captures_iter(value) {
            declared = true;
            let address = &reference[1];
            let key = &reference[2];
            let scope = &graph.nodes[consumer].prefix;
            let producer = resource_path(scope, Path::new(address))
                .ok()
                .and_then(|p| self.outputs.resolve(p))
                .and_then(|p| self.ids.get(&p).copied());
            let Some(producer) = producer else {
                graph.nodes[consumer].notes.push(Note {
                    field: field.into(),
                    line,
                    message: format!("Unresolved reference · {}", &reference[0]),
                });
                continue;
            };
            graph.connect(Link {
                producer,
                consumer,
                field: field.into(),
                line,
                key: key.into(),
                declared,
                recorded: self
                    .outputs
                    .maps
                    .get(&graph.nodes[producer].path)
                    .is_some_and(|m| m.contains_key(key)),
                evidence: reference[0].into(),
            });
        }
        if declared {
            return;
        }
        match self.values.get(value).map(Vec::as_slice) {
            Some(&[(producer, key)]) if producer != consumer => graph.connect(Link {
                producer,
                consumer,
                field: field.into(),
                line,
                key: key.into(),
                declared: false,
                recorded: true,
                evidence: value.into(),
            }),
            Some(candidates) if candidates.len() > 1 => {
                let examples: Vec<_> = candidates
                    .iter()
                    .take(3)
                    .map(|(id, key)| format!("{}[{key}]", graph.nodes[*id].path))
                    .collect();
                let more = if candidates.len() > examples.len() {
                    ", …"
                } else {
                    ""
                };
                graph.nodes[consumer].notes.push(Note {
                    field: field.into(),
                    line,
                    message: format!(
                        "“{value}” matches {} outputs · {}{more}",
                        candidates.len(),
                        examples.join(", ")
                    ),
                });
            }
            _ => {}
        }
    }
}

impl ResourceMap {
    fn connect(&mut self, link: Link) {
        let id = self.links.len();
        self.nodes[link.consumer].inputs.push(id);
        self.nodes[link.producer].consumers.push(id);
        self.links.push(link);
    }

    fn group(&mut self) {
        let mut seen = vec![false; self.nodes.len()];
        for (start, node) in self.nodes.iter().enumerate() {
            if node.inputs.is_empty() && node.consumers.is_empty() {
                self.isolated.push(start);
                continue;
            }
            if seen[start] {
                continue;
            }
            let mut group = Vec::new();
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(id) = stack.pop() {
                group.push(id);
                let node = &self.nodes[id];
                for next in node
                    .inputs
                    .iter()
                    .map(|&i| self.links[i].producer)
                    .chain(node.consumers.iter().map(|&i| self.links[i].consumer))
                {
                    if !seen[next] {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
            // Put the producer with the most recorded uses first. Break ties by path.
            group.sort_by_key(|&i| (Reverse(self.nodes[i].consumers.len()), i));
            self.groups.push(group);
        }
        self.groups.sort_by_key(|g| (Reverse(g.len()), g[0]));
    }
}

pub fn scan(root: &Path, cancel: &AtomicBool) -> Result<ResourceMap> {
    let mut prefixes: Vec<_> = project::config(root)?.prefixes.into_keys().collect();
    prefixes.sort();
    let repo = Repository::open(root)?;
    let mut resources = definitions(&repo, &prefixes, cancel)?;
    let mut outputs = Outputs::default();
    let mut graph = ResourceMap::default();
    for prefix in &prefixes {
        running(cancel)?;
        if let Err(err) = outputs.load(root, prefix, &mut resources, &mut graph.issues, cancel) {
            graph
                .issues
                .push(format!("Output maps for {prefix} · {err}"));
        }
    }
    for (path, prefix) in resources {
        let mut keys: Vec<_> = outputs
            .maps
            .get(&path)
            .into_iter()
            .flat_map(|m| m.keys().cloned())
            .collect();
        keys.sort();
        graph.nodes.push(Resource {
            path,
            prefix,
            outputs: keys,
            ..Default::default()
        });
    }
    let index = Index::new(&graph.nodes, &outputs);
    for id in 0..graph.nodes.len() {
        running(cancel)?;
        let name = graph.nodes[id].path.clone();
        let path = Path::new(&name);
        let result = project::local_copy(root, path).and_then(|source| {
            if let Some(source) = source {
                graph.nodes[id].stamp = Some(stamp(&source)?);
                fields::scan(&extension(path), &source, |field, text, line| {
                    index.match_field(&mut graph, id, field, text, line)
                })
                .context("Reading fields")?;
            } else if !outputs.maps.contains_key(&name) {
                anyhow::bail!("File disappeared during the scan");
            }
            Ok(())
        });
        if let Err(err) = result {
            graph.issues.push(format!("{name} · {err:#}"));
            graph.nodes[id].notes.push(Note {
                field: "Definition".into(),
                line: None,
                message: format!("{err:#}"),
            });
        }
    }
    running(cancel)?;
    graph.group();
    graph.issues.sort();
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, path: &str, body: &str) -> Result<()> {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, body)?;
        Ok(())
    }

    #[test]
    fn traces_imported_outputs_across_scopes_and_back_to_the_reading_field() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        Repository::init(root)?;
        write(
            root,
            project::CONFIG,
            r#"AutoschematicConfig(prefixes: {
            "network/prod": Prefix(connectors: [Connector(shortname: "aws/vpc", spec: Cargo(name: "vpc"))]),
            "apps": Prefix(connectors: []),
        })"#,
        )?;
        project::import(
            root,
            "network/prod",
            "aws/vpc",
            Path::new("vpc/by-id.ron"),
            Path::new("network/prod/vpc/shared.ron"),
            "Vpc(name: \"vpc-1234\")",
            OutputMap::from([("id".into(), "vpc-1234".into())]),
        )?;
        write(
            root,
            "network/prod/routes.ron",
            "Routes(vpc: Some(\"out://vpc//by-id.ron[id]\"), pending: \"out://vpc/shared.ron[arn]\")",
        )?;
        write(
            root,
            "apps/ec2.ron",
            "// \"vpc-1234\"\nInstance(\n network: [Config(vpc: r#\"vpc-1234\"#)],\n tags: {\"vpc-1234\": \"prefix-vpc-1234\"},\n)",
        )?;
        write(
            root,
            "apps/cluster.yaml",
            "spec:\n  network: vpc-1234\n---\nspec: {}\n",
        )?;
        write(
            root,
            "apps/dns.json",
            r#"{"target":"vpc-1234","escaped":"vpc-\u0031234"}"#,
        )?;
        write(
            root,
            "unconfigured/ignored.ron",
            r#"Ignore(id: "vpc-1234")"#,
        )?;
        write(root, ".gitignore", "apps/ignored.json\n.autoschematic/\n")?;
        write(root, "apps/ignored.json", r#"{"target":"vpc-1234"}"#)?;
        let graph = scan(root, &AtomicBool::new(false))?;
        assert!(graph.issues.is_empty(), "{:?}", graph.issues);
        assert_eq!(graph.groups.len(), 1);
        assert_eq!(graph.groups[0].len(), 5);
        assert!(graph.isolated.is_empty());
        assert_eq!(graph.links.len(), 6);
        let root_id = graph.groups[0][0];
        assert_eq!(graph.nodes[root_id].path, "network/prod/vpc/shared.ron");
        assert!(graph.links.iter().all(|e| e.producer == root_id));
        assert!(
            graph
                .links
                .iter()
                .any(|e| e.field == "network[0].vpc" && e.line == Some(3) && !e.declared)
        );
        assert!(
            graph
                .links
                .iter()
                .any(|e| e.field == "document[1].spec.network" && !e.declared)
        );
        assert!(
            graph
                .links
                .iter()
                .any(|e| e.evidence == "out://vpc//by-id.ron[id]" && e.declared && e.recorded)
        );
        assert!(
            graph
                .links
                .iter()
                .any(|e| e.key == "arn" && e.declared && !e.recorded)
        );
        Ok(())
    }

    #[test]
    fn ambiguous_values_dangling_refs_and_pointer_cycles_do_not_merge_groups() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        project::create(root, "/", &["github".into()])?;
        for path in ["one", "two"] {
            write(
                root,
                &format!(".autoschematic/{path}.ron.out.json"),
                r#"{"OutputMap":{"id":"shared-id"}}"#,
            )?;
        }
        for (from, to) in [("a", "b"), ("b", "a")] {
            write(
                root,
                &format!(".autoschematic/{from}.ron.out.json"),
                &format!(r#"{{"PointerToVirtual":"{to}.ron"}}"#),
            )?;
        }
        write(
            root,
            "read.ron",
            r#"Reads(inputs: ["shared-id", "out://a.ron[key]", "out://../other.ron[key]"])"#,
        )?;
        write(root, "broken.json", "{")?;
        write(root, ".autoschematic/bad.ron.out.json", "invalid")?;
        let graph = scan(root, &AtomicBool::new(false))?;
        assert!(graph.links.is_empty());
        assert_eq!(graph.isolated.len(), 4);
        assert_eq!(graph.issues.len(), 2);
        let read = graph.nodes.iter().find(|n| n.path == "read.ron").unwrap();
        assert_eq!(read.notes.len(), 3);
        assert!(read.notes[0].message.contains("one.ron[id], two.ron[id]"));
        assert!(
            graph
                .nodes
                .iter()
                .find(|n| n.path == "one.ron")
                .unwrap()
                .stamp
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn mutual_references_form_one_group_and_rescan_reflects_disk_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        project::create(root, "/", &["github".into()])?;
        write(root, "a.ron", r#"A(v: "out://b.ron[id]")"#)?;
        write(root, "b.ron", r#"B(v: "out://a.ron[id]")"#)?;
        let cancel = AtomicBool::new(false);
        let graph = scan(root, &cancel)?;
        assert_eq!(graph.groups, [vec![0, 1]]);
        assert_eq!(graph.links.len(), 2);
        fs::remove_file(root.join("b.ron"))?;
        let next = scan(root, &cancel)?;
        assert!(next.links.is_empty());
        assert_eq!(next.nodes[0].notes.len(), 1);
        cancel.store(true, Ordering::Relaxed);
        assert!(scan(root, &cancel).is_err());
        Ok(())
    }

    #[test]
    fn uses_the_working_tree_and_keeps_symlinks_outside_the_scan() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        project::create(root, "team/prod", &["github".into()])?;
        let repo = Repository::open(root)?;
        let mut index = repo.index()?;
        for path in ["team/prod/kept.ron", "team/prod/deleted.ron"] {
            write(root, path, "Original()")?;
            index.add_path(Path::new(path))?;
        }
        index.write()?;
        write(
            root,
            "team/prod/kept.ron",
            r#"Changed(value: "out://missing.ron[id]")"#,
        )?;
        fs::remove_file(root.join("team/prod/deleted.ron"))?;
        let outside = tempfile::tempdir()?;
        write(outside.path(), "escaped.ron", "Outside()")?;
        std::os::unix::fs::symlink(
            outside.path().join("escaped.ron"),
            root.join("team/prod/link.ron"),
        )?;
        std::os::unix::fs::symlink(outside.path(), root.join(".autoschematic"))?;
        let graph = scan(root, &AtomicBool::new(false))?;
        assert_eq!(graph.nodes.len(), 1);
        assert_eq!(graph.nodes[0].path, "team/prod/kept.ron");
        assert_eq!(graph.nodes[0].notes.len(), 1);
        assert_eq!(graph.issues.len(), 1);
        assert!(graph.issues[0].contains("Symbolic link"));
        Ok(())
    }
}
