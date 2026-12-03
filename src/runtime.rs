use std::path::{Path, PathBuf};

// Desktop launchers do not inherit an interactive shell's PATH. Keep bundled
// helpers ahead of system versions, and find connectors installed by Cargo.
pub fn configure() -> anyhow::Result<()> {
    let executable = std::env::current_exe()?;
    let mut paths = helper_paths(&executable);
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    if let Some(home) = home {
        paths.push(PathBuf::from(&home).join(".cargo/bin"));
        paths.push(PathBuf::from(home).join(".local/bin"));
    }
    if let Some(existing) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    let path = std::env::join_paths(paths)?;
    // SAFETY: called at process entry, before Qt, Tokio, or any worker threads.
    unsafe { std::env::set_var("PATH", path) };
    Ok(())
}

fn helper_paths(executable: &Path) -> Vec<PathBuf> {
    let Some(bin) = executable.parent() else {
        return vec![];
    };
    vec![bin.to_owned(), bin.join("nvim/bin")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_tools_are_resolved_relative_to_the_app() {
        assert_eq!(
            helper_paths(Path::new("/Applications/Batik.app/Contents/MacOS/batik")),
            [
                PathBuf::from("/Applications/Batik.app/Contents/MacOS"),
                PathBuf::from("/Applications/Batik.app/Contents/MacOS/nvim/bin"),
            ]
        );
    }
}
