use std::path::Path;
use std::process::{Child, Command, Stdio};

use anyhow::{Context, Result, bail};

/// Keep the desktop's file chooser separate from Qt Quick's controls and theme.
pub struct Picker(Child);

impl Picker {
    pub fn open(title: &str, initial: &Path) -> Result<Option<Self>> {
        if !cfg!(target_os = "linux") {
            return Ok(None);
        }
        let kde = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .any(|s| s.eq_ignore_ascii_case("KDE"));
        let programs = if kde {
            ["kdialog", "zenity"]
        } else {
            ["zenity", "kdialog"]
        };
        for program in programs {
            let mut cmd = Command::new(program);
            if program == "kdialog" {
                cmd.args(["--title", title, "--getexistingdirectory"])
                    .arg(initial);
            } else {
                cmd.args([
                    "--file-selection",
                    "--directory",
                    "--title",
                    title,
                    "--filename",
                ])
                .arg(initial.join(""));
            }
            match cmd.stdin(Stdio::null()).stdout(Stdio::piped()).spawn() {
                Ok(child) => return Ok(Some(Self(child))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e).context("Opening the system folder dialog"),
            }
        }
        Ok(None)
    }

    pub fn poll(&mut self) -> Result<Option<String>> {
        use std::io::Read;
        let Some(status) = self.0.try_wait()? else {
            return Ok(None);
        };
        if status.code() == Some(1) {
            return Ok(Some(String::new()));
        }
        if !status.success() {
            bail!("System folder dialog exited with {status}");
        }
        let mut path = String::new();
        self.0
            .stdout
            .take()
            .context("Folder dialog output")?
            .read_to_string(&mut path)?;
        if path.ends_with('\n') {
            path.pop();
        }
        Ok(Some(path))
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
