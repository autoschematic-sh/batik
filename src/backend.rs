use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
};

use anyhow::{Context, Result, bail};
use qtbridge::qobject;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{editor, picker::Picker, project, remote::Request, terminal};

pub static WINDOW_READY: AtomicBool = AtomicBool::new(false);

struct Pending {
    _input: ChildStdin,
    result: Receiver<Result<Value>>,
    output: Arc<Mutex<String>>,
}

#[derive(Default)]
pub struct Backend {
    root: Option<PathBuf>,
    pending: Option<Pending>,
    picker: Option<Picker>,
    editor: Option<editor::Session>,
    terminal: Option<terminal::Session>,
}

fn reply<T: Serialize>(result: Result<T>) -> String {
    match result {
        Ok(data) => json!({ "data": data }),
        Err(e) => json!({ "error": format!("{e:#}") }),
    }
    .to_string()
}

fn append_line(buffer: &mut String, line: &str, limit: usize) {
    buffer.push_str(line);
    buffer.push('\n');
    if buffer.len() > limit {
        let start = buffer.ceil_char_boundary(buffer.len() - limit);
        buffer.drain(..start);
    }
}

impl Backend {
    fn root(&self) -> Result<&Path> {
        self.root.as_deref().context("Open a project first")
    }

    fn start(&mut self, request: Request) -> Result<()> {
        self.pending.take();
        let root = self.root()?.to_owned();
        let mut child = Command::new(std::env::current_exe()?)
            .current_dir(&root)
            .arg("--connector-request")
            .arg(serde_json::to_string(&request)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Starting connector worker")?;
        let input = child.stdin.take().context("Opening worker pipe")?;
        let stderr = child.stderr.take().context("Opening worker output")?;
        let output = Arc::new(Mutex::new(String::new()));
        let stream = output.clone();
        let stderr_reader = thread::spawn(move || {
            let mut tail = String::new();
            for bytes in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&bytes);
                append_line(&mut stream.lock().unwrap(), &line, 128 * 1024);
                append_line(&mut tail, &line, 4096);
            }
            tail
        });
        let (send, result) = channel();
        thread::spawn(move || {
            let result = (|| {
                let out = child.wait_with_output()?;
                let stderr = stderr_reader.join().unwrap_or_default();
                if !out.status.success() {
                    bail!(
                        "Connector worker exited with {}.\n{}",
                        out.status,
                        stderr.trim()
                    );
                }
                let mut data: Value =
                    serde_json::from_slice(&out.stdout).context("Reading connector response")?;
                if let (Some(path), Some(remote)) = (
                    data["path"].as_str(),
                    data["content"].as_str().map(str::to_owned),
                ) {
                    let local = project::local_copy(&root, Path::new(path))?;
                    data["exists"] = json!(local.is_some());
                    if let Some(local) = local {
                        data["comparison"] = json!(crate::diff::compare(&local, &remote));
                        data["local"] = json!(local);
                    }
                }
                Ok(data)
            })();
            let _ = send.send(result);
        });
        self.pending = Some(Pending {
            _input: input,
            output,
            result,
        });
        Ok(())
    }
}

#[qobject(Singleton, ConvertToCamelCase)]
impl Backend {
    #[qslot]
    fn window_ready(&self) {
        WINDOW_READY.store(true, Ordering::Relaxed);
    }

    #[qslot]
    fn editor_choices(&self) -> String {
        json!(editor::choices()).to_string()
    }

    #[qslot]
    fn validate_editor(&self, command: String) -> String {
        reply(editor::Session::validate(&command))
    }

    #[qslot]
    fn open_editor(&mut self, path: String, original: String, command: String) -> String {
        reply((|| {
            let (session, opened) =
                editor::Session::open(self.root()?, path.into(), original, &command)?;
            self.editor = Some(session);
            Ok(opened)
        })())
    }

    #[qslot]
    fn save_editor(&mut self) -> String {
        reply(
            self.editor
                .as_mut()
                .context("The editor has closed")
                .and_then(editor::Session::save),
        )
    }

    #[qslot]
    fn poll_editor(&mut self) -> String {
        let Some(editor) = &mut self.editor else {
            return String::new();
        };
        let events = editor.poll();
        if events.is_empty() {
            String::new()
        } else {
            json!(events).to_string()
        }
    }

    #[qslot]
    fn close_editor(&mut self) {
        self.editor.take();
    }

    #[qslot]
    fn open_terminal(&mut self) -> String {
        reply((|| {
            let session = terminal::Session::start(self.root()?, None)?;
            let id = session.id();
            self.terminal = Some(session);
            Ok(id)
        })())
    }

    #[qslot]
    fn close_terminal(&mut self) {
        self.terminal.take();
    }

    #[qslot]
    fn pick_folder(&mut self, title: String, initial: String) -> String {
        let initial = PathBuf::from(initial);
        let folder = if initial.is_dir() {
            initial
        } else {
            std::env::current_dir().unwrap_or_default()
        };
        reply(Picker::open(&title, &folder).map(|child| {
            self.picker = child;
            self.picker.is_some()
        }))
    }

    #[qslot]
    fn poll_picker(&mut self) -> String {
        let Some(picker) = &mut self.picker else {
            return String::new();
        };
        let result = match picker.poll() {
            Ok(None) => return String::new(),
            Ok(Some(path)) => Ok(path),
            Err(e) => Err(e),
        };
        self.picker.take();
        reply(result)
    }

    #[qslot]
    fn folder_path(&self, location: String) -> String {
        url::Url::parse(&location)
            .ok()
            .and_then(|u| u.to_file_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    #[qslot]
    fn starters(&self) -> String {
        json!(project::STARTERS).to_string()
    }

    #[qslot]
    fn open_project(&mut self, path: String) -> String {
        let result = project::open(Path::new(&path));
        if let Ok(project) = &result {
            self.pending.take();
            if self.root.as_ref() != Some(&project.root) {
                self.terminal.take();
            }
            self.root = Some(project.root.clone());
        }
        reply(result)
    }

    #[qslot]
    fn create_project(&mut self, path: String, prefix: String, selected: String) -> String {
        reply((|| {
            let connectors: Vec<String> = serde_json::from_str(&selected)?;
            let project = project::create(Path::new(&path), &prefix, &connectors)?;
            if self.root.as_ref() != Some(&project.root) {
                self.terminal.take();
            }
            self.root = Some(project.root.clone());
            Ok(project)
        })())
    }

    #[qslot]
    fn create_template(&self, prefix: String, address: String, content: String) -> String {
        reply((|| {
            let root = self.root()?;
            anyhow::ensure!(
                project::config(root)?.prefixes.contains_key(&prefix),
                "Prefix is no longer configured"
            );
            let path = project::under_prefix(&prefix, Path::new(&address))?;
            project::write_new(root, &path, &content)?;
            Ok(path)
        })())
    }

    #[qslot]
    fn children(&self, path: String) -> String {
        reply(
            self.root()
                .and_then(|r| project::children(r, Path::new(&path))),
        )
    }

    #[qslot]
    fn only_folder(&self, path: String) -> String {
        // A directory that cannot be read stays collapsed. Expanding it uses
        // children(), which reports the filesystem error to the user.
        self.root()
            .and_then(|root| project::only_folder(root, Path::new(&path)))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    #[qslot]
    fn read_file(&self, path: String) -> String {
        reply(self.root().and_then(|r| project::read(r, Path::new(&path))))
    }

    #[qslot]
    fn import_file(
        &self,
        prefix: String,
        connector: String,
        address: String,
        path: String,
        content: String,
        outputs: String,
    ) -> String {
        reply(self.root().and_then(|r| {
            project::import(
                r,
                &prefix,
                &connector,
                Path::new(&address),
                Path::new(&path),
                &content,
                serde_json::from_str(&outputs)?,
            )
        }))
    }

    #[qslot]
    fn request(
        &mut self,
        operation: String,
        prefix: String,
        connector: String,
        address: String,
    ) -> String {
        reply(self.start(Request {
            operation,
            prefix,
            connector,
            address: address.into(),
        }))
    }

    #[qslot]
    fn poll(&mut self) -> String {
        let Some(job) = &self.pending else {
            return String::new();
        };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                let chunk = std::mem::take(&mut *job.output.lock().unwrap());
                return if chunk.is_empty() {
                    String::new()
                } else {
                    json!({ "output": chunk }).to_string()
                };
            }
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("The connector worker stopped")),
        };
        let chunk = std::mem::take(&mut *job.output.lock().unwrap());
        self.pending.take();
        match result {
            Ok(data) => json!({"output": chunk, "data": data}),
            Err(err) => json!({"output": chunk, "error": format!("{err:#}")}),
        }
        .to_string()
    }

    #[qslot]
    fn cancel(&mut self) -> String {
        self.pending
            .take()
            .map(|job| std::mem::take(&mut *job.output.lock().unwrap()))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::append_line;

    #[test]
    fn terminal_tail_remains_valid_utf8_at_the_limit() {
        let mut buffer = String::new();
        append_line(&mut buffer, "old", 7);
        append_line(&mut buffer, "等待中", 7);
        assert_eq!(buffer, "待中\n");
    }
}
