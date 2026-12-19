use crate::{project, terminal};
use anyhow::{Context, Result, bail, ensure};
use rmpv::Value;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value as Json, json};
use std::{
    io::{BufReader, Read, Write},
    path::Path,
    sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel},
    thread,
    time::{Duration, Instant},
};

pub struct Editor {
    session: terminal::Session,
    requests: SyncSender<RpcRequest>,
    state_request: Option<Receiver<Result<String>>>,
    _endpoint: tempfile::TempDir,
}

const RPC_ACTION: &str =
    "local a = vim.json.decode(...); return vim.json.encode(BatikEditor(a[1], a[2]))";

struct RpcRequest {
    code: &'static str,
    args: Json,
    reply: Sender<Result<String>>,
}

#[derive(Serialize)]
pub struct Opened {
    pub session: u32,
    pub editable: bool,
}

#[derive(Deserialize, Serialize)]
pub struct State {
    pub revision: u32,
    pub diagnostics: Option<Vec<Diagnostic>>,
    pub dirty: bool,
    pub active_path: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Diagnostic {
    path: String,
    line: u32,
    column: u32,
    severity: u8,
    message: String,
}

pub fn parse_theme(theme: &str) -> Result<Json> {
    let palette: Json = serde_json::from_str(theme)?;
    for key in [
        "background",
        "foreground",
        "muted",
        "accent",
        "link",
        "warning",
        "selected",
    ] {
        let color = palette[key]
            .as_str()
            .context("Missing editor theme color")?;
        ensure!(
            color.len() == 7 && color.starts_with('#'),
            "Invalid editor theme color"
        );
        u32::from_str_radix(&color[1..], 16)?;
    }
    Ok(palette)
}

fn editor_endpoint(directory: &tempfile::TempDir) -> String {
    #[cfg(unix)]
    {
        directory.path().join("rpc").to_string_lossy().into_owned()
    }
    #[cfg(windows)]
    {
        format!(
            r"\\.\pipe\{}",
            directory.path().file_name().unwrap().to_string_lossy()
        )
    }
}

#[cfg(unix)]
fn connect(address: &str) -> std::io::Result<impl Read + Write> {
    std::os::unix::net::UnixStream::connect(address)
}

#[cfg(windows)]
fn connect(address: &str) -> std::io::Result<impl Read + Write> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(address)
}

fn rpc_loop(stream: impl Read + Write, requests: Receiver<RpcRequest>) {
    let mut stream = BufReader::new(stream);
    for (number, request) in requests.into_iter().enumerate() {
        let id = number as u64;
        let params = Value::Array(vec![
            Value::from(request.code),
            Value::Array(vec![Value::from(request.args.to_string())]),
        ]);
        let message = Value::Array(vec![0.into(), id.into(), "nvim_exec_lua".into(), params]);
        let result = (|| -> Result<Value> {
            rmpv::encode::write_value(stream.get_mut(), &message)?;
            stream.get_mut().flush()?;
            loop {
                let response = rmpv::decode::read_value(&mut stream)?;
                if let Some(fields) = response.as_array()
                    && fields.len() == 4
                    && fields[0].as_u64() == Some(1)
                    && fields[1].as_u64() == Some(id)
                {
                    return Ok(response);
                }
            }
        })();
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                let _ = request
                    .reply
                    .send(Err(error).context("Neovim control connection ended"));
                break;
            }
        };
        let response = response.as_array().unwrap();
        let result = if response[2].is_nil() {
            response[3]
                .as_str()
                .map(str::to_owned)
                .context("Invalid Neovim reply")
        } else {
            Err(anyhow::anyhow!(
                "{}",
                response[2]
                    .as_array()
                    .and_then(|error| error.get(1))
                    .and_then(Value::as_str)
                    .unwrap_or("Neovim could not complete the request")
            ))
        };
        let _ = request.reply.send(result);
    }
}

impl Editor {
    pub fn start(root: &Path) -> Result<Self> {
        // Control the same Neovim instance as the PTY without sending editor keystrokes.
        let builder = tempfile::Builder::new()
            .prefix("batik-nvim-")
            .rand_bytes(24)
            .to_owned();
        #[cfg(unix)]
        let endpoint = builder.tempdir_in("/tmp")?;
        #[cfg(windows)]
        let endpoint = builder.tempdir()?;
        let address = editor_endpoint(&endpoint);
        let mut args: Vec<String> = ["--clean", "-n", "-i", "NONE", "--listen"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        args.extend([
            address.clone(),
            "--cmd".into(),
            format!("lua {}", include_str!("viewer.lua")),
        ]);
        let session = terminal::Session::start(root, Some(("nvim".into(), args)))
            .context("Starting Neovim")?;
        let (requests, queue) = sync_channel(4);
        let (ready, status) = channel();
        thread::Builder::new()
            .name("neovim-rpc".into())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(2);
                let stream = loop {
                    match connect(&address) {
                        Ok(stream) => break stream,
                        Err(error) if Instant::now() >= deadline => {
                            let _ = ready.send(Err(error));
                            return;
                        }
                        Err(_) => thread::sleep(Duration::from_millis(15)),
                    }
                };
                if ready.send(Ok(())).is_ok() {
                    rpc_loop(stream, queue);
                }
            })?;
        status
            .recv_timeout(Duration::from_millis(2200))?
            .context("Connecting to Neovim")?;
        let editor = Self {
            session,
            requests,
            state_request: None,
            _endpoint: endpoint,
        };
        // --listen can accept RPCs while Neovim is still loading the --cmd script.
        // Only retry the readiness probe, never a potentially mutating editor action.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !editor.call::<bool>(
            "return tostring(vim.v.vim_did_enter == 1 and type(BatikEditor) == 'function')",
            Json::Null,
        )? {
            ensure!(
                Instant::now() < deadline,
                "Neovim did not initialize the Batik viewer"
            );
            thread::sleep(Duration::from_millis(10));
        }
        Ok(editor)
    }

    fn request(&self, code: &'static str, args: Json) -> Result<Receiver<Result<String>>> {
        let (reply, response) = channel();
        self.requests
            .try_send(RpcRequest { code, args, reply })
            .map_err(|error| match error {
                std::sync::mpsc::TrySendError::Full(_) => anyhow::anyhow!("Neovim is busy"),
                std::sync::mpsc::TrySendError::Disconnected(_) => {
                    anyhow::anyhow!("Neovim is no longer running")
                }
            })?;
        Ok(response)
    }

    fn call<T: DeserializeOwned>(&self, code: &'static str, args: Json) -> Result<T> {
        let response = self.request(code, args)?;
        let result = response
            .recv_timeout(Duration::from_millis(400))
            .context("Neovim did not respond")??;
        Ok(serde_json::from_str(&result)?)
    }

    pub fn open(&mut self, root: &Path, path: &Path, line: i32) -> Result<Opened> {
        let editable = path == Path::new(project::CONFIG);
        self.state_request = None;
        if !self.action::<bool>("select", json!([path, line]))? {
            if editable {
                // An absent configuration opens in Neovim so it can be created.
                project::local_copy(root, path)?;
            } else {
                project::read(root, path)?;
            }
            self.action::<()>("open", json!([path, line, editable]))?;
        }
        Ok(Opened {
            session: self.id(),
            editable,
        })
    }

    pub fn id(&self) -> u32 {
        self.session.id()
    }

    pub fn exited(&self) -> bool {
        self.session.exit_status().is_some()
    }

    fn action<T: DeserializeOwned>(&self, name: &str, args: Json) -> Result<T> {
        self.call(RPC_ACTION, json!([name, args]))
    }

    pub fn close(&mut self, path: &str) -> Result<()> {
        self.state_request = None;
        self.action("close", json!([path]))
    }

    pub fn refresh(&self, path: &str) -> Result<()> {
        self.action("refresh", json!([path]))
    }

    pub fn reload_config(&self) -> Result<()> {
        self.action("reload_config", json!([]))
    }

    pub fn theme(&self, theme: &Json) -> Result<()> {
        self.action("theme", json!([theme]))
    }

    pub fn save(&self) -> Result<()> {
        self.action("save", json!([]))
    }

    #[cfg(test)]
    fn state(&self, revision: u32) -> Result<State> {
        self.action("state", json!([revision]))
    }

    pub fn poll_state(&mut self, revision: u32) -> Result<Option<State>> {
        if let Some(response) = &self.state_request {
            return match response.try_recv() {
                Ok(result) => {
                    self.state_request = None;
                    Ok(Some(serde_json::from_str(&result?)?))
                }
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => {
                    self.state_request = None;
                    bail!("Neovim control connection ended")
                }
            };
        }
        self.state_request = Some(self.request(RPC_ACTION, json!(["state", [revision]]))?);
        Ok(None)
    }

    pub fn ensure_clean(&self) -> Result<()> {
        if !self.exited() && self.action::<bool>("dirty", json!([]))? {
            bail!("Save autoschematic.ron or discard its edits in Neovim first");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    fn neovim_available() -> bool {
        Command::new("nvim").arg("--version").output().is_ok()
    }

    #[test]
    fn config_can_be_repaired_without_enabling_writes_for_other_tabs() -> Result<()> {
        if !neovim_available() {
            return Ok(());
        }
        let root = tempfile::tempdir()?;
        git2::Repository::init(root.path())?;
        let config = Path::new(project::CONFIG);
        let config_path = root.path().join(config);
        let other = Path::new("example.ron");
        let original = "first\nsecond\nthird\n";
        fs::write(&config_path, "invalid\n")?;
        fs::write(root.path().join(other), original)?;

        let mut editor = Editor::start(root.path())?;
        let opened = editor.open(root.path(), config, 0)?;
        assert!(opened.editable);
        assert!(project::open(root.path())?.config_error.is_some());
        editor.call::<()>(
            "vim.api.nvim_buf_set_lines(0, 0, -1, true, { 'AutoschematicConfig(prefixes: {})' }); return 'null'",
            Json::Null,
        )?;
        assert!(editor.ensure_clean().is_err());
        assert!(editor.close(project::CONFIG).is_err());

        let resource = editor.open(root.path(), other, 3)?;
        assert_eq!(resource.session, opened.session);
        assert!(!resource.editable);
        let state: Json = editor.call(
            "return vim.json.encode({vim.fn.line('.'), vim.bo.readonly, vim.bo.modifiable})",
            Json::Null,
        )?;
        assert_eq!(state, json!([3, true, false]));
        assert!(
            editor
                .call::<()>("vim.cmd('write!'); return 'null'", Json::Null)
                .is_err()
        );
        assert_eq!(fs::read_to_string(root.path().join(other))?, original);

        editor.open(root.path(), config, 0)?;
        editor.refresh(project::CONFIG)?;
        assert!(editor.state(0)?.dirty);
        editor.save()?;
        assert!(project::open(root.path())?.config_error.is_none());
        assert!(!editor.state(0)?.dirty);
        editor.open(root.path(), other, 0)?;
        assert_eq!(
            editor.call::<u32>("return vim.json.encode(vim.fn.line('.'))", Json::Null)?,
            3
        );
        editor.close(project::CONFIG)?;
        fs::remove_file(&config_path)?;
        editor.open(root.path(), config, 0)?;
        editor.call::<()>(
            "vim.api.nvim_buf_set_lines(0, 0, -1, true, { 'AutoschematicConfig(prefixes: {})' }); return 'null'",
            Json::Null,
        )?;
        editor.save()?;
        assert!(project::open(root.path())?.config_error.is_none());
        assert!(!root.path().join("nvim.log").exists());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn project_tabs_share_lsp_diagnostics_and_pointer_hover_keeps_the_cursor() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        if !neovim_available() {
            return Ok(());
        }
        let root = tempfile::tempdir()?;
        let bin = root.path().join("bin");
        fs::create_dir(&bin)?;
        let server = bin.join("autoschematic-lsp");
        fs::write(&server, include_str!("../tests/fixtures/lsp.py"))?;
        fs::set_permissions(&server, fs::Permissions::from_mode(0o755))?;
        let source = "Example(\n  field: \"value\",\n)\n";
        fs::write(root.path().join("example.ron"), source)?;
        fs::write(root.path().join("settings.json"), "{}\n")?;

        let mut editor = Editor::start(root.path())?;
        let mut path = vec![bin];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        editor.call::<()>(
            "vim.env.PATH = vim.json.decode(...); return 'null'",
            json!(std::env::join_paths(path)?.to_string_lossy()),
        )?;
        let example = Path::new("example.ron");
        editor.open(root.path(), example, 1)?;
        editor.open(root.path(), Path::new("settings.json"), 0)?;
        editor.open(root.path(), example, 0)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut state = editor.state(0)?;
        while state.diagnostics.as_ref().is_none_or(Vec::is_empty) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
            state = editor.state(0)?;
        }
        let diagnostics = state.diagnostics.unwrap();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, "Batik fixture diagnostic");
        assert_eq!(diagnostics[0].line, 2);
        assert!(editor.state(state.revision)?.diagnostics.is_none());
        let syntax: String = editor.call(
            "return vim.json.encode(vim.fn.synIDattr(vim.fn.synID(1, 1, 1), 'name'))",
            Json::Null,
        )?;
        assert!(syntax.starts_with("ron") && syntax != "ron", "{syntax}");

        editor.call::<()>(
            "vim.api.nvim_input_mouse('move', '', '', 0, 1, 9); return 'null'",
            Json::Null,
        )?;
        let check = r#"
            for _, buf in ipairs(vim.api.nvim_list_bufs()) do
                if vim.api.nvim_buf_is_loaded(buf) then
                    local text = table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
                    if text:find('Batik fixture hover documentation', 1, true) then return 'true' end
                end
            end
            return 'false'
        "#;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !editor.call::<bool>(check, Json::Null)? && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let messages = fs::read_to_string(root.path().join("lsp-requests.jsonl"))?;
        let messages: Vec<Json> = messages
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        assert_eq!(
            messages
                .iter()
                .filter(|m| m["method"] == "initialize")
                .count(),
            1
        );
        assert_eq!(
            messages
                .iter()
                .filter(|m| m["method"] == "textDocument/didOpen")
                .count(),
            2
        );
        assert!(
            messages
                .iter()
                .any(|m| m["method"] == "textDocument/didOpen"
                    && m["params"]["textDocument"]["text"] == source)
        );
        assert!(
            messages
                .iter()
                .all(|m| m["cwd"].as_str() == root.path().to_str())
        );
        let hover = messages
            .iter()
            .find(|m| m["method"] == "textDocument/hover" && m["params"]["position"]["line"] == 1)
            .context("Missing pointer hover request")?;
        assert_eq!(hover["params"]["position"]["line"], 1);
        assert!(editor.call::<bool>(check, Json::Null)?);
        assert_eq!(
            editor.call::<u32>("return vim.json.encode(vim.fn.line('.'))", Json::Null)?,
            1
        );
        editor.close("example.ron")?;
        assert!(editor.state(0)?.diagnostics.unwrap().is_empty());
        assert_eq!(fs::read_to_string(root.path().join("example.ron"))?, source);
        Ok(())
    }
}
