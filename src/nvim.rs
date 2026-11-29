use std::{
    io::BufReader,
    net::Shutdown,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::{editor::Event, project};

const START_LUA: &str = r#"
local host, file, text, clean, body = ...
local function setup()
    local ok, err = pcall(assert(loadstring(body)), host, file, text, clean)
    if not ok then vim.rpcnotify(host, 'batik_error', tostring(err)) end
end
if vim.v.vim_did_enter == 1 then
    setup()
else
    vim.api.nvim_create_autocmd('VimEnter', {once = true, callback = setup})
end
"#;

struct Channel {
    stopped: AtomicBool,
    writer: Mutex<Option<UnixStream>>,
}

impl Channel {
    fn send(&self, message: Value) -> Result<()> {
        let mut writer = self.writer.lock().unwrap();
        let writer = writer
            .as_mut()
            .context("The editor is still starting or has closed")?;
        rmp_serde::encode::write(writer, &message).context("Sending to Neovim")
    }
}

pub struct Adapter {
    channel: Arc<Channel>,
    address_dir: tempfile::TempDir,
}

impl Adapter {
    pub fn new() -> Result<Self> {
        Ok(Self {
            channel: Arc::new(Channel {
                stopped: AtomicBool::new(false),
                writer: Mutex::new(None),
            }),
            address_dir: tempfile::Builder::new().prefix("batik-nvim-").tempdir()?,
        })
    }

    pub fn arguments(&self, args: &mut Vec<String>) -> Result<()> {
        args.extend([
            "-n".into(),
            "-i".into(),
            "NONE".into(),
            "--listen".into(),
            self.address_dir
                .path()
                .join("rpc")
                .to_str()
                .context("Invalid socket path")?
                .to_owned(),
        ]);
        Ok(())
    }

    pub fn connect(
        &self,
        root: PathBuf,
        path: PathBuf,
        original: String,
        clean: bool,
        tx: Sender<Event>,
    ) {
        let address = self.address_dir.path().join("rpc");
        let channel = self.channel.clone();
        thread::spawn(move || {
            let result = connect(&address, &channel).and_then(|stream| {
                read_messages(stream, &channel, &tx, &root, &path, original, clean)
            });
            if let Err(error) = result
                && !channel.stopped.load(Ordering::Acquire)
            {
                let _ = tx.send(Event::Problem {
                    message: format!("{error:#}"),
                });
            }
        });
    }

    pub fn save(&self) -> Result<()> {
        self.channel.send(json!([
            0,
            3,
            "nvim_exec_lua",
            [
                "vim.api.nvim_buf_call(vim.g.batik_document, function() vim.cmd.write() end)",
                []
            ]
        ]))
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        self.channel.stopped.store(true, Ordering::Release);
        if let Some(stream) = self.channel.writer.lock().unwrap().take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn connect(address: &Path, channel: &Channel) -> Result<UnixStream> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        match UnixStream::connect(address) {
            Ok(stream) => return Ok(stream),
            Err(error) if Instant::now() >= deadline => {
                return Err(error).context("Connecting to Neovim's terminal session");
            }
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(error).context("Opening Neovim's local save connection");
            }
            Err(_) if channel.stopped.load(Ordering::Acquire) => bail!("Editor was closed"),
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn read_messages(
    stream: UnixStream,
    channel: &Channel,
    tx: &Sender<Event>,
    root: &Path,
    path: &Path,
    mut baseline: String,
    clean: bool,
) -> Result<()> {
    stream.set_write_timeout(Some(Duration::from_millis(250)))?;
    {
        let mut writer = channel.writer.lock().unwrap();
        if channel.stopped.load(Ordering::Acquire) {
            return Ok(());
        }
        *writer = Some(stream.try_clone()?);
    }
    channel.send(json!([0, 1, "nvim_get_api_info", []]))?;
    let mut reader = BufReader::new(stream);
    while let Ok(message) = rmpv::decode::read_value(&mut reader) {
        let Some(parts) = message.as_array() else {
            continue;
        };
        match parts.as_slice() {
            [kind, id, method, args]
                if kind.as_u64() == Some(0) && method.as_str() == Some("batik_write") =>
            {
                let text = args[0].as_str().context("Invalid editor text")?;
                let result = project::save(root, path, &baseline, text);
                let response = match result {
                    Ok(()) => {
                        baseline = text.to_owned();
                        let _ = tx.send(Event::Saved {
                            content: baseline.clone(),
                        });
                        Value::Null
                    }
                    Err(error) => {
                        let message = format!("{error:#}");
                        let _ = tx.send(Event::Problem {
                            message: message.clone(),
                        });
                        json!(message)
                    }
                };
                channel.send(json!([1, id.as_u64(), null, response]))?;
            }
            [kind, id, error, result] if kind.as_u64() == Some(1) => {
                if !error.is_nil() {
                    // :write errors are also displayed in the terminal. The adapter
                    // sends Batik's guarded-write error when it rejects the save.
                    if id.as_u64() != Some(3) {
                        let _ = tx.send(Event::Problem {
                            message: error.to_string(),
                        });
                    }
                } else if id.as_u64() == Some(1) {
                    let host = result[0].as_u64().context("Missing Neovim channel")?;
                    channel.send(json!([
                        0,
                        2,
                        "nvim_exec_lua",
                        [
                            START_LUA,
                            [host, path, baseline, clean, include_str!("nvim.lua")]
                        ]
                    ]))?;
                }
            }
            [kind, method, args] if kind.as_u64() == Some(2) => {
                let event = match method.as_str() {
                    Some("batik_ready") => Event::Ready,
                    Some("batik_dirty") => Event::Dirty {
                        modified: args[0].as_bool().unwrap_or(false),
                    },
                    Some("batik_error") => Event::Problem {
                        message: args[0]
                            .as_str()
                            .unwrap_or("Neovim startup failed")
                            .to_owned(),
                    },
                    _ => continue,
                };
                let _ = tx.send(event);
            }
            _ => {}
        }
    }
    Ok(())
}
