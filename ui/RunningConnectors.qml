import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ScrollView {
    id: panel
    required property var processes
    clip: true; contentWidth: availableWidth
    ColumnLayout {
        width: panel.availableWidth; spacing: 0
        Label {
            visible: !Object.keys(panel.processes).length
            Layout.margins: 14; text: "No running connectors"; color: Theme.muted
        }
        Repeater {
            model: Object.keys(panel.processes).sort()
            ColumnLayout {
                id: group
                required property string modelData
                property bool expanded: true
                Layout.fillWidth: true; spacing: 2
                Tool { text: group.modelData; glyph: group.expanded ? "down" : "right"; onClicked: group.expanded = !group.expanded }
                Repeater {
                    model: group.expanded ? Object.keys(panel.processes[group.modelData] || {}).sort() : []
                    RowLayout {
                        required property string modelData
                        readonly property var stats: panel.processes[group.modelData]?.[modelData]?.Alive
                        Layout.fillWidth: true; Layout.leftMargin: 18; Layout.rightMargin: 12
                        Rectangle { width: 6; height: 6; radius: 3; color: stats ? Theme.accent : Theme.warning }
                        Label { Layout.fillWidth: true; text: modelData; elide: Text.ElideMiddle; color: Theme.ink }
                        Label { text: stats ? stats.cpu_usage.toFixed(1) + "%   " + (stats.memory / 1048576).toFixed(1) + " MiB" : "Exited"; font.pixelSize: 10; color: Theme.secondary }
                    }
                }
            }
        }
    }
}
