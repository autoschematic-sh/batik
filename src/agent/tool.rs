use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const NAME: &str = "autoschematic";

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    Project,
    Catalogue,
    Files {
        #[serde(default)]
        folder: PathBuf,
        #[serde(default)]
        offset: usize,
    },
    Read {
        path: PathBuf,
        #[serde(default)]
        offset: usize,
    },
    Write {
        path: PathBuf,
        content: String,
        revision: Option<String>,
    },
    Delete {
        path: PathBuf,
        revision: String,
    },
    AddPrefix {
        prefix: String,
    },
    RemovePrefix {
        prefix: String,
    },
    AddConnector {
        prefix: String,
        connector: String,
        source_prefix: Option<String>,
    },
    RemoveConnector {
        prefix: String,
        connector: String,
    },
    SetPrefixOption {
        prefix: String,
        option: PrefixOption,
        value: Option<String>,
    },
    SetConnectorOption {
        prefix: String,
        connector: String,
        option: ConnectorOption,
        value: Option<String>,
    },
    Install {
        prefix: String,
        connector: String,
    },
    ListRemote {
        prefix: String,
        connector: String,
        #[serde(default)]
        offset: usize,
    },
    Scan {
        #[serde(default)]
        folder: PathBuf,
        #[serde(default)]
        overwrite: bool,
    },
    Import {
        prefix: String,
        connector: String,
        address: PathBuf,
        #[serde(default)]
        overwrite: bool,
    },
    Templates {
        prefix: String,
        connector: String,
        #[serde(default)]
        offset: usize,
    },
    KubeContexts {
        prefix: String,
    },
    Unbundle {
        path: PathBuf,
    },
    Render {
        path: PathBuf,
    },
    Drift {
        path: PathBuf,
    },
    AcceptRemote {
        path: PathBuf,
        revision: String,
    },
    Plan {
        paths: Vec<PathBuf>,
    },
    FocusContext {
        summary: String,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrefixOption {
    Description,
    ResourceGroup,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorOption {
    AwsProfile,
    AwsRegion,
    KubeContext,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum WorkspaceChange {
    #[default]
    None,
    Files,
    Config,
    Installations,
}

impl WorkspaceChange {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Files => "files",
            Self::Config => "config",
            Self::Installations => "installations",
        }
    }
}

impl Tool {
    pub fn change(&self) -> WorkspaceChange {
        match self {
            Self::Unbundle { .. }
            | Self::Write { .. }
            | Self::Delete { .. }
            | Self::Scan { .. }
            | Self::Import { .. }
            | Self::AcceptRemote { .. } => WorkspaceChange::Files,
            Self::AddPrefix { .. }
            | Self::RemovePrefix { .. }
            | Self::AddConnector { .. }
            | Self::RemoveConnector { .. }
            | Self::SetPrefixOption { .. }
            | Self::SetConnectorOption { .. } => WorkspaceChange::Config,
            Self::Install { .. } => WorkspaceChange::Installations,
            Self::Project
            | Self::Catalogue
            | Self::Files { .. }
            | Self::Read { .. }
            | Self::ListRemote { .. }
            | Self::Templates { .. }
            | Self::KubeContexts { .. }
            | Self::Render { .. }
            | Self::Drift { .. }
            | Self::Plan { .. }
            | Self::FocusContext { .. } => WorkspaceChange::None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Project => "Inspect project".into(),
            Self::Catalogue => "Read connector catalogue".into(),
            Self::Files { folder, .. } => format!("List working tree · {}", folder_name(folder)),
            Self::Read { path, .. } => format!("Read {}", path.display()),
            Self::Write { path, .. } => format!("Write {}", path.display()),
            Self::Delete { path, .. } => format!("Delete local {}", path.display()),
            Self::AddPrefix { prefix } => format!("Add prefix {prefix}"),
            Self::RemovePrefix { prefix } => format!("Remove prefix {prefix}"),
            Self::AddConnector {
                prefix, connector, ..
            } => format!("Add {connector} · {prefix}"),
            Self::RemoveConnector { prefix, connector } => format!("Remove {connector} · {prefix}"),
            Self::SetPrefixOption { prefix, .. } => format!("Configure prefix {prefix}"),
            Self::SetConnectorOption {
                prefix, connector, ..
            } => {
                format!("Configure {connector} · {prefix}")
            }
            Self::Install { prefix, connector } => format!("Install {connector} · {prefix}"),
            Self::ListRemote {
                prefix, connector, ..
            } => format!("List remote · {prefix} / {connector}"),
            Self::Scan { folder, .. } => format!("Scan infrastructure · {}", folder_name(folder)),
            Self::Import { address, .. } => format!("Import {}", address.display()),
            Self::Templates {
                prefix, connector, ..
            } => format!("Read templates · {prefix} / {connector}"),
            Self::KubeContexts { prefix } => format!("List Kubernetes contexts · {prefix}"),
            Self::Unbundle { path } => format!("Expand bundle · {}", path.display()),
            Self::Render { path } => format!("Render {}", path.display()),
            Self::Drift { path } => format!("Check drift · {}", path.display()),
            Self::AcceptRemote { path, .. } => format!("Accept remote · {}", path.display()),
            Self::Plan { paths } => format!("Plan {} resource(s)", paths.len()),
            Self::FocusContext { .. } => "Summarize context".into(),
        }
    }
}

fn folder_name(path: &std::path::Path) -> String {
    if path.as_os_str().is_empty() {
        ".".into()
    } else {
        path.display().to_string()
    }
}

pub const DESCRIPTION: &str =
    "Inspect or edit the active Autoschematic working tree and ask Batik to review a plan.";

pub fn schema(allow_edits: bool) -> Value {
    let mut schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["action"],
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "project", "catalogue", "files", "read", "write", "delete",
                    "add_prefix", "remove_prefix", "add_connector", "remove_connector",
                    "set_prefix_option", "set_connector_option", "install",
                    "list_remote", "scan", "import", "templates", "unbundle", "kube_contexts", "render", "drift",
                    "accept_remote", "plan", "focus_context"
                ],
                "description": concat!(
                    "project: branch, prefixes and connectors. catalogue: installable connector names. ",
                    "files(folder?,offset?): saved definitions and Git status. read(path,offset?): definition text and revision. ",
                    "write(path,content,revision?): replace with the current revision from read or omit for a new file. ",
                    "delete(path,revision): remove a saved definition. ",
                    "add_prefix/remove_prefix(prefix). add_connector(prefix,connector,source_prefix?) uses the catalogue or copies an existing configured spec. remove_connector(prefix,connector). ",
                    "set_prefix_option(prefix,option,value?): description or resource_group. ",
                    "set_connector_option(prefix,connector,option,value?): aws_profile, aws_region or kube_context. kube_contexts(prefix) lists available Kubernetes context names. ",
                    "install(prefix,connector): install a configured package or initialize a configured local connector. ",
                    "list_remote(prefix,connector,offset?): list physical addresses. ",
                    "scan(folder?,overwrite?): import resources under a project folder. ",
                    "import(prefix,connector,address,overwrite?): import one physical address. ",
                    "templates(prefix,connector,offset?): get connector skeletons to adapt and write. ",
                    "unbundle(path): render a bundle and write its generated definitions in the working tree. ",
                    "render(path): preview out:// substitutions. drift(path): compare local intent to live state. ",
                    "accept_remote(path,revision): replace the local definition with fresh remote state. ",
                    "plan(paths): review selected working-tree definitions or tracked deletions. ",
                    "focus_context(summary): replace earlier context with a summary for this turn."
                )
            },
            "path": {"type": "string", "description": "Resource path relative to the project root."},
            "paths": {"type": "array", "items": {"type":"string"}, "description": "Explicit project-relative paths to plan together."},
            "folder": {"type": "string", "description": "Project-relative folder. Omit for the entire project."},
            "offset": {"type":"integer", "minimum":0, "description": "Pagination offset returned by the preceding result."},
            "prefix": {"type":"string", "description": "Configured prefix, or / for the root prefix."},
            "connector": {"type":"string", "description": "Connector shortname."},
            "source_prefix": {"type":"string","description":"Existing prefix whose configured connector to reuse."},
            "address": {"type":"string", "description": "Physical address returned by list_remote, relative to its prefix."},
            "content": {"type":"string", "description": "Full text of a resource definition."},
            "revision": {"type":"string", "description": "Revision returned by read or drift, required to change an existing definition."},
            "overwrite": {"type":"boolean", "description": "Whether to replace existing local definitions during import or scan. Defaults to false."},
            "option": {"type":"string", "enum":["description","resource_group","aws_profile","aws_region","kube_context"]},
            "value": {"type":"string", "description": "Option value. Omit to clear the option."},
            "summary": {"type":"string", "description": "Important facts and decisions to keep in context."}
        }
    });
    if !allow_edits {
        let action = &mut schema["properties"]["action"];
        action["enum"] = json!([
            "project",
            "catalogue",
            "files",
            "read",
            "list_remote",
            "templates",
            "kube_contexts",
            "render",
            "drift",
            "plan",
            "focus_context"
        ]);
        action["description"] = json!(concat!(
            "Inspect only. project, catalogue, files(folder?,offset?), read(path,offset?), ",
            "list_remote(prefix,connector,offset?), templates(prefix,connector,offset?), ",
            "kube_contexts(prefix), render(path), drift(path), plan(paths) for human review, ",
            "focus_context(summary). Local edits and installations are disabled."
        ));
    }
    schema
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_cannot_request_apply_or_smuggle_arguments() {
        for value in [
            json!({"action":"apply","paths":["prod/app.ron"]}),
            json!({"action":"op_exec","path":"dev/a"}),
            json!({"action":"account","command":{"operation":"claude_login"}}),
            json!({"action":"plan","paths":["prod/app.ron"],"approve":true}),
            json!({"action":"install","prefix":"prod","connector":"k8s","command":"shell"}),
        ] {
            assert!(serde_json::from_value::<Tool>(value).is_err());
        }
        assert!(matches!(
            serde_json::from_value::<Tool>(json!({"action":"plan","paths":["prod/app.ron"]})),
            Ok(Tool::Plan { .. })
        ));
    }
}
