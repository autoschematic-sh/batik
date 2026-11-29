use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::{nvim, project, terminal};

#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Event {
    Ready,
    Dirty { modified: bool },
    Saved { content: String },
    Problem { message: String },
    Exited,
    Finished,
}

#[derive(Serialize)]
pub struct Opened {
    id: u32,
    name: String,
    managed: bool,
}

enum Integration {
    Neovim(nvim::Adapter),
    Staged {
        directory: tempfile::TempDir,
        filename: PathBuf,
        baseline: String,
    },
}

pub struct Session {
    terminal: terminal::Session,
    integration: Integration,
    events: Receiver<Event>,
    root: PathBuf,
    path: PathBuf,
    exited: bool,
}

fn executable(command: &str) -> bool {
    let path = Path::new(command);
    let usable = |path: &Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if path.components().count() > 1 {
        path.is_absolute() && usable(path)
    } else {
        env::var_os("PATH")
            .is_some_and(|dirs| env::split_paths(&dirs).any(|dir| usable(&dir.join(path))))
    }
}

fn parse(command: &str) -> Result<(String, Vec<String>)> {
    let mut words = shell_words::split(command)
        .context("Check the editor command's quoting")?
        .into_iter();
    let program = words.next().context("Enter a terminal editor command")?;
    ensure!(
        executable(&program),
        "Editor executable is unavailable: {program}"
    );
    Ok((program, words.collect()))
}

pub fn choices() -> Vec<String> {
    let mut commands = [env::var("VISUAL").ok(), env::var("EDITOR").ok()]
        .into_iter()
        .flatten()
        .chain(
            [
                "nvim --clean",
                "nvim",
                "vim",
                "nano",
                "micro",
                "helix",
                "hx",
                "emacs -nw",
            ]
            .into_iter()
            .map(String::from),
        );
    let mut available = Vec::new();
    for command in &mut commands {
        if !available.contains(&command) && parse(&command).is_ok() {
            available.push(command);
        }
    }
    available
}

impl Session {
    pub fn open(
        root: &Path,
        path: PathBuf,
        baseline: String,
        command: &str,
    ) -> Result<(Self, Opened)> {
        ensure!(
            project::read(root, &path)? == baseline,
            "The file changed on disk. Reopen it before editing."
        );
        let (program, mut args) = parse(command)?;
        let name = Path::new(&program)
            .file_name()
            .context("Invalid editor executable")?
            .to_string_lossy()
            .into_owned();
        let (send, events) = mpsc::channel();
        let clean = args.iter().any(|arg| arg == "--clean");
        let (integration, managed) = if name == "nvim" {
            let adapter = nvim::Adapter::new()?;
            adapter.arguments(&mut args)?;
            (Integration::Neovim(adapter), true)
        } else {
            let directory = tempfile::Builder::new().prefix("batik-edit-").tempdir()?;
            let filename = PathBuf::from(path.file_name().context("Missing file name")?);
            let draft = directory.path().join(&filename);
            fs::write(&draft, &baseline).context("Creating a draft for the terminal editor")?;
            args.push(draft.to_str().context("Invalid draft path")?.into());
            (
                Integration::Staged {
                    directory,
                    filename,
                    baseline: baseline.clone(),
                },
                false,
            )
        };
        let session = terminal::Session::start(root, Some((program, args)))?;
        let opened = Opened {
            id: session.id(),
            name,
            managed,
        };
        if let Integration::Neovim(adapter) = &integration {
            adapter.connect(root.to_owned(), path.clone(), baseline, clean, send);
        }
        Ok((
            Self {
                terminal: session,
                integration,
                events,
                root: root.to_owned(),
                path,
                exited: false,
            },
            opened,
        ))
    }

    pub fn save(&mut self) -> Result<Vec<Event>> {
        match &self.integration {
            Integration::Neovim(adapter) => {
                adapter.save()?;
                Ok(Vec::new())
            }
            Integration::Staged { .. } => {
                ensure!(
                    self.exited,
                    "Save and exit in the terminal editor to apply its changes"
                );
                self.apply_draft()
            }
        }
    }

    fn apply_draft(&mut self) -> Result<Vec<Event>> {
        let Integration::Staged {
            directory,
            filename,
            baseline,
        } = &mut self.integration
        else {
            return Ok(Vec::new());
        };
        let content = project::read(directory.path(), filename).with_context(|| {
            format!(
                "Reading editor draft {}",
                directory.path().join(&*filename).display()
            )
        })?;
        let mut events = Vec::new();
        if content != *baseline {
            project::save(&self.root, &self.path, baseline, &content).with_context(|| {
                format!(
                    "Draft available at {}",
                    directory.path().join(&*filename).display()
                )
            })?;
            *baseline = content.clone();
            events.push(Event::Saved { content });
        }
        events.push(Event::Finished);
        Ok(events)
    }

    pub fn poll(&mut self) -> Vec<Event> {
        let mut events: Vec<_> = self.events.try_iter().collect();
        if !self.exited
            && let Some(status) = self.terminal.exit_status()
        {
            self.exited = true;
            match &self.integration {
                Integration::Neovim(_) => {
                    if status != 0 {
                        events.push(Event::Problem {
                            message: format!("Terminal editor exited with status {status}."),
                        });
                    }
                    events.push(Event::Finished);
                }
                Integration::Staged {
                    directory,
                    filename,
                    ..
                } if status != 0 => {
                    let draft = directory.path().join(filename);
                    events.push(Event::Exited);
                    events.push(Event::Problem {
                        message: format!(
                            "Terminal editor exited with status {status}.\nDraft available at {}",
                            draft.display()
                        ),
                    });
                }
                Integration::Staged { .. } => match self.apply_draft() {
                    Ok(applied) => events.extend(applied),
                    Err(error) => {
                        events.push(Event::Exited);
                        events.push(Event::Problem {
                            message: format!("{error:#}"),
                        });
                    }
                },
            }
        }
        events
    }

    pub fn validate(command: &str) -> Result<()> {
        parse(command).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    fn until(session: &mut Session, predicate: impl Fn(&Event) -> bool) -> Event {
        let deadline = Instant::now() + Duration::from_secs(7);
        let mut seen = Vec::new();
        loop {
            for event in session.poll() {
                if predicate(&event) {
                    return event;
                }
                seen.push(event);
            }
            assert!(Instant::now() < deadline, "Editor stalled after {seen:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn terminal_editor_applies_draft_on_exit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = PathBuf::from("resource with spaces.yaml");
        fs::write(dir.path().join(&path), "old\n")?;
        let (mut session, opened) = Session::open(
            dir.path(),
            path.clone(),
            "old\n".into(),
            r#"/bin/sh -c 'printf "new\n" > "$1"' batik-editor"#,
        )?;
        assert!(!opened.managed);
        until(
            &mut session,
            |event| matches!(event, Event::Saved { content } if content == "new\n"),
        );
        assert_eq!(fs::read_to_string(dir.path().join(path))?, "new\n");
        Ok(())
    }

    #[test]
    fn terminal_editor_keeps_draft_on_external_conflict() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = PathBuf::from("resource.yaml");
        let file = dir.path().join(&path);
        fs::write(&file, "old\n")?;
        let (mut session, _) = Session::open(
            dir.path(),
            path,
            "old\n".into(),
            r#"/bin/sh -c 'read -r line; printf "%s\n" "$line" > "$1"' batik-editor"#,
        )?;
        fs::write(&file, "outside\n")?;
        session.terminal.write_input(b"draft\r");
        until(
            &mut session,
            |event| matches!(event, Event::Problem { message } if message.contains("changed on disk")),
        );
        assert_eq!(fs::read_to_string(&file)?, "outside\n");
        let Integration::Staged {
            directory,
            filename,
            ..
        } = &session.integration
        else {
            unreachable!()
        };
        assert_eq!(
            fs::read_to_string(directory.path().join(filename))?,
            "draft\n"
        );
        Ok(())
    }

    #[test]
    fn neovim_tui_preserves_guarded_writes_and_write_quit() -> Result<()> {
        if !executable("nvim") {
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let path = PathBuf::from("resource.yaml");
        let file = dir.path().join(&path);
        let original = "first\r\nimage: old";
        fs::write(&file, original)?;

        let (mut session, opened) =
            Session::open(dir.path(), path.clone(), original.into(), "nvim --clean")?;
        assert!(opened.managed);
        until(&mut session, |event| {
            matches!(event, Event::Ready | Event::Problem { .. })
        })
        .expect_ready();
        session.terminal.write_input(b"G$ciwnew\x1b:w\r");
        until(
            &mut session,
            |event| matches!(event, Event::Saved { content } if content == "first\r\nimage: new"),
        );
        assert_eq!(fs::read(&file)?, b"first\r\nimage: new");
        fs::write(&file, "external")?;
        session.terminal.write_input(b"u:w\r");
        until(
            &mut session,
            |event| matches!(event, Event::Problem { message } if message.contains("changed on disk")),
        );
        assert_eq!(fs::read_to_string(&file)?, "external");
        drop(session);

        fs::write(&file, original)?;
        let (mut session, _) = Session::open(dir.path(), path, original.into(), "nvim --clean")?;
        until(&mut session, |event| {
            matches!(event, Event::Ready | Event::Problem { .. })
        })
        .expect_ready();
        session.terminal.write_input(b"G$ciwnew\x1b:wq\r");
        until(&mut session, |event| matches!(event, Event::Finished));
        assert_eq!(fs::read(&file)?, b"first\r\nimage: new");
        Ok(())
    }

    impl Event {
        fn expect_ready(self) {
            assert!(matches!(self, Self::Ready), "{self:?}");
        }
    }
}
