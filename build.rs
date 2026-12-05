use std::{env, path::PathBuf, process::Command};

use qt_build_utils::{QtBuild, QtTool};

fn main() {
    println!("cargo:rerun-if-changed=ui/terminal_item.cpp");
    println!("cargo:rerun-if-changed=ui/terminal_ffi.h");
    println!("cargo:rerun-if-env-changed=QMAKE");

    let qt = QtBuild::new(["Core", "Gui", "Qml", "Quick"].map(str::to_owned).to_vec())
        .expect("Find the Qt 6 development installation");
    let moc = qt
        .installation()
        .try_find_tool(QtTool::Moc)
        .expect("Find Qt moc");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = Command::new(moc)
        .arg("ui/terminal_item.cpp")
        .arg("-o")
        .arg(out.join("terminal_item.moc"))
        .status()
        .expect("Run Qt moc");
    assert!(status.success(), "Generate TerminalSurface meta-object");

    let mut build = cc::Build::new();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.flag("/Zc:__cplusplus").flag("/permissive-");
    }
    for framework in qt.framework_paths() {
        build.flag(format!("-F{}", framework.display()));
    }
    build
        .cpp(true)
        .std("c++17")
        .pic(true)
        .include(&out)
        .includes(qt.include_paths())
        .file("ui/terminal_item.cpp")
        .compile("batik_terminal_item");
    qt.cargo_link_libraries(&mut build);
}
