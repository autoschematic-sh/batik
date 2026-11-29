use qtbridge::include_bytes_qml;

pub fn register() {
    include_bytes_qml!("Main.qml", "batik");
    include_bytes_qml!("Launcher.qml", "batik");
    include_bytes_qml!("Theme.qml", "batik");
    include_bytes_qml!("Glyph.qml", "batik");
    include_bytes_qml!("Tool.qml", "batik");
    include_bytes_qml!("Explorer.qml", "batik");
    include_bytes_qml!("ProjectSetup.qml", "batik");
    include_bytes_qml!("Templates.qml", "batik");
    include_bytes_qml!("Comparison.qml", "batik");
    include_bytes_qml!("TerminalEditor.qml", "batik");
    include_bytes_qml!("Document.qml", "batik");
    include_bytes_qml!("OutputPane.qml", "batik");
    include_bytes_qml!("qmldir", "batik");
}
