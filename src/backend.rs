use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
};

use anyhow::{Context, Result};
use qtbridge::qobject;
use serde::Serialize;
use serde_json::json;

use crate::{builder, editor, map, picker::Picker, project, remote::Request, terminal, worker};

pub static WINDOW_READY: AtomicBool = AtomicBool::new(false);

struct MapScan {
    cancel: Arc<AtomicBool>,
    result: Receiver<String>,
}

impl Drop for MapScan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Backend {
    root: Option<PathBuf>,
    worker: Option<worker::Client>,
    map_scan: Option<MapScan>,
    picker: Option<Picker>,
    editor: Option<editor::Editor>,
    editor_theme: Option<serde_json::Value>,
    terminal: Option<terminal::Session>,
    output: terminal::Transcript,
    errors: terminal::Transcript,
}

fn reply<T: Serialize>(result: Result<T>) -> String {
    match result {
        Ok(data) => json!({ "data": data }),
        Err(e) => json!({ "error": format!("{e:#}") }),
    }
    .to_string()
}

pub(crate) fn append_line(buffer: &mut String, line: &str, limit: usize) {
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

    fn select_root(&mut self, root: Option<PathBuf>) {
        if self.root != root {
            self.worker.take();
            self.map_scan.take();
            self.terminal.take();
            self.editor.take();
            self.root = root;
        }
    }
}

#[qobject(Singleton, ConvertToCamelCase)]
impl Backend {
    #[qslot]
    fn window_ready(&self) {
        WINDOW_READY.store(true, Ordering::Relaxed);
    }

    #[qslot]
    fn set_theme(&mut self, terminal_palette: String, editor_palette: String) -> String {
        reply((|| {
            terminal::set_palette(serde_json::from_str(&terminal_palette)?)?;
            let palette = editor::parse_theme(&editor_palette)?;
            if let Some(editor) = &self.editor {
                editor.theme(&palette)?;
            }
            self.editor_theme = Some(palette);
            Ok(())
        })())
    }

    #[qslot]
    fn open_viewer(&mut self, path: String, line: i32) -> String {
        reply((|| {
            let root = self.root()?.to_owned();
            if self.editor.is_none() {
                let editor = editor::Editor::start(&root)?;
                if let Some(palette) = &self.editor_theme {
                    editor.theme(palette)?;
                }
                self.editor = Some(editor);
            }
            self.editor
                .as_mut()
                .unwrap()
                .open(&root, Path::new(&path), line)
        })())
    }

    #[qslot]
    fn close_viewer(&mut self, path: String) -> String {
        reply(
            self.editor
                .as_mut()
                .map_or(Ok(()), |editor| editor.close(&path)),
        )
    }

    #[qslot]
    fn refresh_viewer(&self, path: String) -> String {
        reply(
            self.editor
                .as_ref()
                .map_or(Ok(()), |editor| editor.refresh(&path)),
        )
    }

    #[qslot]
    fn reload_editor_config(&self) -> String {
        reply(
            self.editor
                .as_ref()
                .map_or(Ok(()), editor::Editor::reload_config),
        )
    }

    #[qslot]
    fn editor_state(&mut self, revision: u32) -> String {
        match &mut self.editor {
            Some(editor) if editor.exited() => json!({ "exitedSession": editor.id() }).to_string(),
            Some(editor) => reply(editor.poll_state(revision)),
            None => String::new(),
        }
    }

    #[qslot]
    fn save_viewer(&self) -> String {
        reply(self.editor.as_ref().map_or(Ok(()), editor::Editor::save))
    }

    #[qslot]
    fn check_editor(&self) -> String {
        reply(
            self.editor
                .as_ref()
                .map_or(Ok(()), editor::Editor::ensure_clean),
        )
    }

    #[qslot]
    fn reset_editor(&mut self) {
        self.editor.take();
    }

    #[qslot]
    fn close_project(&mut self) {
        self.select_root(None);
    }

    #[qslot]
    fn catalogue(&self) -> String {
        json!(builder::CATALOGUE.keys().collect::<Vec<_>>()).to_string()
    }

    #[qslot]
    fn configure(&self, action: String, prefix: String, name: String) -> String {
        reply((|| {
            if let Some(editor) = &self.editor {
                editor.ensure_clean()?;
            }
            builder::change(self.root()?, &action, &prefix, &name)
        })())
    }

    #[qslot]
    fn panel_sessions(&mut self) -> String {
        json!({ "output": self.output.id(), "errors": self.errors.id() }).to_string()
    }

    #[qslot]
    fn append_output(&mut self, content: String, heading: bool) {
        self.output.append(&content, heading.then_some(36));
    }

    #[qslot]
    fn set_errors(&mut self, content: String, highlight: bool) {
        self.errors.clear();
        self.errors
            .append(&content, Some(if highlight { 31 } else { 39 }));
    }

    #[qslot]
    fn clear_output(&mut self) {
        self.output.clear();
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
    fn config_stamp(&self) -> String {
        self.root()
            .ok()
            .and_then(|root| root.join(project::CONFIG).metadata().ok())
            .map(|m| format!("{}:{:?}", m.len(), m.modified().ok()))
            .unwrap_or_default()
    }

    #[qslot]
    fn open_project(&mut self, path: String) -> String {
        let result = project::open(Path::new(&path));
        if let Ok(project) = &result {
            self.select_root(Some(project.root.clone()));
            if project.config_error.is_some() {
                self.worker.take();
                self.map_scan.take();
            }
        }
        reply(result)
    }

    #[qslot]
    fn create_project(&mut self, path: String, prefix: String, selected: String) -> String {
        reply((|| {
            let connectors: Vec<String> = serde_json::from_str(&selected)?;
            let project = project::create(Path::new(&path), &prefix, &connectors)?;
            self.select_root(Some(project.root.clone()));
            Ok(project)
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
    fn scan_map(&mut self) -> String {
        self.map_scan.take();
        reply((|| {
            let root = self.root()?.to_owned();
            let (send, result) = channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let worker_cancel = cancel.clone();
            thread::Builder::new()
                .name("resource-map".into())
                .spawn(move || {
                    let graph = map::scan(&root, &worker_cancel);
                    if !worker_cancel.load(Ordering::Relaxed) {
                        let _ = send.send(reply(graph));
                    }
                })?;
            self.map_scan = Some(MapScan { cancel, result });
            Ok(())
        })())
    }

    #[qslot]
    fn poll_map(&mut self) -> String {
        let Some(scan) = &self.map_scan else {
            return String::new();
        };
        let response = match scan.result.try_recv() {
            Ok(response) => response,
            Err(TryRecvError::Empty) => return String::new(),
            Err(TryRecvError::Disconnected) => {
                reply::<()>(Err(anyhow::anyhow!("The resource scan stopped")))
            }
        };
        self.map_scan.take();
        response
    }

    #[qslot]
    fn cancel_map(&mut self) {
        self.map_scan.take();
    }

    #[qslot]
    fn map_source(&self, path: String, stamp: String) -> String {
        reply((|| {
            let content = project::read(self.root()?, Path::new(&path))?;
            Ok(json!({ "current": map::stamp(&content)? == stamp, "content": content }))
        })())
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
    fn request(&mut self, payload: String) -> String {
        reply((|| {
            let request: Request = serde_json::from_str(&payload)?;
            if self.worker.is_none() {
                self.worker = Some(worker::Client::new(self.root()?)?);
            }
            self.worker.as_mut().unwrap().request(request)
        })())
    }

    #[qslot]
    fn poll(&mut self) -> String {
        let Some(worker) = &self.worker else {
            return String::new();
        };
        let (events, stopped) = worker.poll();
        if stopped {
            self.worker.take();
        }
        events
    }

    #[qslot]
    fn cancel(&self, id: u32) {
        if let Some(worker) = &self.worker {
            worker.cancel(id.into());
        }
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
