use crate::{project, terminal};
use anyhow::{Context, Result};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

static THEME: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new("{}".into()));

pub fn set_theme(theme: &str) -> Result<String> {
    let palette: serde_json::Value = serde_json::from_str(theme)?;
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
        anyhow::ensure!(
            color.len() == 7 && color.starts_with('#'),
            "Invalid editor theme color"
        );
        u32::from_str_radix(&color[1..], 16)?;
    }
    let encoded = serde_json::to_string(&palette)?;
    *THEME.lock().unwrap() = encoded.clone();
    Ok(format!("BatikTheme(vim.json.decode([==[{encoded}]==]))"))
}

pub fn open(root: &Path, path: &Path, line: i32) -> Result<terminal::Session> {
    // Apply the same text and path checks as the fallback inspector.
    project::read(root, path)?;
    let mut args: Vec<String> = [
        "--clean",
        "-R",
        "-M",
        "-n",
        "-i",
        "NONE",
        "--cmd",
        "set nomodeline noexrc",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.extend([
        "--cmd".into(),
        format!(
            "lua vim.g.batik_theme = vim.json.decode([==[{}]==])",
            THEME.lock().unwrap()
        ),
        "--cmd".into(),
        format!("lua {}", include_str!("viewer.lua")),
    ]);
    if line > 0 {
        args.push(format!("+{line}"));
    }
    args.extend(["--".into(), path.to_string_lossy().into_owned()]);
    terminal::Session::start(root, Some(("nvim".into(), args))).context("Starting read-only Neovim")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs, thread,
        time::{Duration, Instant},
    };

    #[test]
    fn viewer_opens_at_source_line_with_edits_and_writes_disabled() -> Result<()> {
        if std::process::Command::new("nvim")
            .arg("--version")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let root = tempfile::tempdir()?;
        let file = Path::new("example.ron");
        let original = "first\nsecond\nthird\n";
        fs::write(root.path().join(file), original)?;
        let viewer = open(root.path(), file, 3)?;
        viewer.write_input(b":call writefile([string(line('.')),string(&readonly),string(&modifiable),string(&write)], 'viewer-state')\r:qa!\r");
        let deadline = Instant::now() + Duration::from_secs(5);
        while viewer.exit_status().is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(viewer.exit_status(), Some(0));
        assert_eq!(
            fs::read_to_string(root.path().join("viewer-state"))?,
            "3\n1\n0\n0\n"
        );
        assert_eq!(fs::read_to_string(root.path().join(file))?, original);
        assert!(!root.path().join("nvim.log").exists());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn syntax_and_hover_work_over_stdio_while_the_source_stays_read_only() -> Result<()> {
        use std::{os::unix::fs::PermissionsExt, process::Command};
        if Command::new("nvim").arg("--version").output().is_err() {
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
        let mut path = vec![bin];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        let check = r#"lua
            local ready = vim.wait(5000, function()
                local clients = (vim.lsp.get_clients or vim.lsp.get_active_clients)({ bufnr = 0 })
                return #clients > 0 and clients[1].initialized
            end)
            assert(ready, 'Autoschematic LSP did not attach')
            vim.lsp.buf.hover({ border = 'rounded' })
            local hovered = vim.wait(5000, function()
                for _, buf in ipairs(vim.api.nvim_list_bufs()) do
                    if vim.api.nvim_buf_is_loaded(buf) then
                        local text = table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
                        if text:find('Batik fixture hover documentation', 1, true) then return true end
                    end
                end
                return false
            end)
            assert(hovered, 'Hover response was not rendered')
            vim.fn.writefile({tostring(vim.bo.readonly), tostring(vim.bo.modifiable), tostring(vim.o.write), vim.bo.filetype, vim.fn.synIDattr(vim.fn.synID(1, 1, 1), 'name')}, 'lsp-state')
        "#;
        let result = Command::new("nvim")
            .args([
                "--headless",
                "--clean",
                "-R",
                "-M",
                "-n",
                "-i",
                "NONE",
                "--cmd",
            ])
            .arg(format!("lua {}", include_str!("viewer.lua")))
            .args(["example.ron", "-c", check, "-c", "qa!"])
            .current_dir(root.path())
            .env("PATH", std::env::join_paths(path)?)
            .env("NVIM_LOG_FILE", "/dev/null")
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let state = fs::read_to_string(root.path().join("lsp-state"))?;
        assert!(state.starts_with("true\nfalse\nfalse\nron\n"), "{state}");
        assert!(
            !state.trim_end().ends_with("ron"),
            "RON syntax did not highlight Example"
        );
        let messages = fs::read_to_string(root.path().join("lsp-requests.jsonl"))?;
        let messages: Vec<serde_json::Value> = messages
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        assert!(messages.iter().any(|m| m["method"] == "textDocument/hover"));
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
        assert_eq!(fs::read_to_string(root.path().join("example.ron"))?, source);
        Ok(())
    }
}
