use qtbridge::include_bytes_qml;

pub fn register() {
    include_bytes_qml!("Main.qml", "batik");
    include_bytes_qml!("Launcher.qml", "batik");
    include_bytes_qml!("Theme.qml", "batik");
    include_bytes_qml!("ResizeHandle.qml", "batik");
    include_bytes_qml!("ManageConnectors.qml", "batik");
    include_bytes_qml!("Glyph.qml", "batik");
    include_bytes_qml!("Tool.qml", "batik");
    include_bytes_qml!("Explorer.qml", "batik");
    include_bytes_qml!("ResourceMap.qml", "batik");
    include_bytes_qml!("MapNavigator.qml", "batik");
    include_bytes_qml!("Neighborhood.qml", "batik");
    include_bytes_qml!("ProjectSetup.qml", "batik");
    include_bytes_qml!("Comparison.qml", "batik");
    include_bytes_qml!("ActivityButton.qml", "batik");
    include_bytes_qml!("EditorTabs.qml", "batik");
    include_bytes_qml!("PrefixBuilder.qml", "batik");
    include_bytes_qml!("RunningConnectors.qml", "batik");
    include_bytes_qml!("WorkbenchMenu.qml", "batik");
    include_bytes_qml!("WorkbenchCombo.qml", "batik");
    include_bytes_qml!("TerminalEditor.qml", "batik");
    include_bytes_qml!("Document.qml", "batik");
    include_bytes_qml!("OutputPane.qml", "batik");
    include_bytes_qml!("AgentPane.qml", "batik");
    include_bytes_qml!("AgentPlan.qml", "batik");
    include_bytes_qml!("AgentSettings.qml", "batik");
    include_bytes_qml!("qmldir", "batik");
}
