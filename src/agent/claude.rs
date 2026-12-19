use std::{fs, path::Path, process::Stdio, time::Duration};

use anyhow::{Context, Result, ensure};
use tokio::{process::Command, time::timeout};

fn command(directory: &Path) -> Result<Command> {
    let profile = directory.join("claude");
    fs::create_dir_all(&profile)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700))?;
    }
    let mut command = Command::new("ant");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("ANTHROPIC_") {
            command.env_remove(name);
        }
    }
    command
        .env("ANTHROPIC_CONFIG_DIR", &profile)
        .current_dir(profile)
        .arg("auth")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    Ok(command)
}

pub async fn login(directory: &Path, cancel: tokio::sync::oneshot::Receiver<()>) -> Result<()> {
    let mut child = command(directory)?
        .args(["login", "--profile", "batik"])
        .stdout(Stdio::null())
        .spawn()
        .context(
            "Install the Claude Platform CLI (ant) to sign in with your Claude Console account",
        )?;
    let status = tokio::select! {
        result = timeout(Duration::from_secs(300),child.wait()) => result.context("Claude sign-in timed out")??,
        _ = cancel => anyhow::bail!("Claude sign-in cancelled."),
    };
    ensure!(
        status.success(),
        "Claude Console sign-in did not complete. Check the Claude Platform CLI installation and try again."
    );
    Ok(())
}

pub async fn token(directory: &Path) -> Result<String> {
    let output = timeout(
        Duration::from_secs(25),
        command(directory)?
            .args(["print-credentials", "--profile", "batik", "--access-token"])
            .output(),
    )
    .await
    .context("Claude credential renewal timed out")??;
    ensure!(output.status.success(), "Sign in to Claude Console again");
    let token = String::from_utf8(output.stdout)?.trim().to_owned();
    ensure!(
        !token.is_empty() && !token.contains(char::is_whitespace),
        "Claude CLI returned an invalid credential"
    );
    Ok(token)
}

pub async fn logout(directory: &Path) -> Result<()> {
    let status = timeout(
        Duration::from_secs(25),
        command(directory)?
            .args(["logout", "--profile", "batik"])
            .stdout(Stdio::null())
            .status(),
    )
    .await
    .context("Claude sign-out timed out")??;
    ensure!(
        status.success(),
        "Claude CLI could not sign out of the Batik profile"
    );
    Ok(())
}
