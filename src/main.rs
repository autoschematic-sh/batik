mod agent;
mod backend;
mod builder;
mod diff;
mod editor;
mod map;
mod picker;
mod project;
mod remote;
#[path = "../ui/resources.rs"]
mod resources;
mod runtime;
mod terminal;
mod worker;

use anyhow::{Result, ensure};
use qtbridge::QApp;

fn main() -> Result<()> {
    runtime::configure()?;
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some("--connector-worker".as_ref()) {
        return worker::serve();
    }
    if first.as_deref() == Some("--version".as_ref()) {
        println!("Batik {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if first.as_deref() == Some("--help".as_ref()) {
        println!("Usage: batik [PROJECT_FOLDER | --version | --help]");
        return Ok(());
    }
    ensure!(
        args.next().is_none(),
        "Usage: batik [PROJECT_FOLDER | --version | --help]"
    );
    let startup = first
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // KDE's platform theme also chooses a Quick Controls style for implicit
    // controls (popup delegates, tooltips). Match the Basic imports in our UI.
    // SAFETY: GUI startup is single-threaded here, before Qt or Tokio starts.
    unsafe { std::env::set_var("QT_QUICK_CONTROLS_STYLE", "Basic") };
    let mut app = QApp::new();
    terminal::register_item();
    resources::register();
    app.application_name("Batik")
        .register::<backend::Backend>()
        .add_initial_property("startupPath", &startup.into())
        .load_qml_from_file("qrc:/batik/Main.qml");
    ensure!(
        backend::WINDOW_READY.load(std::sync::atomic::Ordering::Relaxed),
        "Batik could not load its window. Check that Qt Quick Controls and Dialogs are installed."
    );
    let status = app.run();
    if status != 0 {
        std::process::exit(status);
    }
    Ok(())
}
