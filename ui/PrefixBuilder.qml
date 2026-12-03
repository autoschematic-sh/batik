import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ScrollView {
    id: builder
    required property var prefixes
    property string prefix: ""
    readonly property var names: Object.keys(prefixes).sort()
    readonly property var configured: prefixes[prefix] || []
    signal change(string action, string prefix, string connector)
    signal manage(string prefix)
    clip: true
    contentWidth: availableWidth
    onNamesChanged: if (!names.includes(prefix)) prefix = names[0] || ""
    ColumnLayout {
        width: builder.availableWidth; spacing: 9
        ColumnLayout {
            Layout.fillWidth: true; Layout.margins: 12; spacing: 9
            Label { text: "Prefixes"; color: Theme.ink; font.bold: true }
            RowLayout {
                Layout.fillWidth: true
                TextField {
                    id: newPrefix; Layout.fillWidth: true; Layout.minimumWidth: 30
                    placeholderText: "New prefix path"; placeholderTextColor: Theme.muted; color: Theme.ink; Accessible.name: placeholderText
                    onAccepted: addPrefix.clicked()
                }
                Tool { id: addPrefix; glyph: "plus"; hint: "Create prefix"; framed: true; enabled: !!newPrefix.text.trim()
                    onClicked: { const name = newPrefix.text.trim(); if (name) { builder.change("addPrefix", name, ""); if (builder.names.includes(name)) { builder.prefix = name; newPrefix.clear() } } } }
            }
            RowLayout {
                Layout.fillWidth: true; visible: builder.names.length > 0
                WorkbenchCombo {
                    Layout.fillWidth: true; Layout.minimumWidth: 30
                    model: builder.names; currentIndex: builder.names.indexOf(builder.prefix)
                    Accessible.name: "Selected prefix"; onActivated: i => builder.prefix = builder.names[i]
                }
                Tool { glyph: "close"; hint: "Remove prefix configuration"; onClicked: removePrefix.open() }
            }
            Rectangle { Layout.fillWidth: true; Layout.topMargin: 4; implicitHeight: 1; color: Theme.line }
            Label { text: "Configured connectors"; color: Theme.ink; font.bold: true; visible: !!builder.prefix }
            Label { text: "No connectors configured"; color: Theme.muted; visible: !!builder.prefix && !builder.configured.length }
            Repeater {
                model: builder.configured
                RowLayout {
                    required property string modelData
                    Layout.fillWidth: true
                    Label { Layout.fillWidth: true; text: modelData; elide: Text.ElideMiddle; color: Theme.ink }
                }
            }
            Tool { text: "Manage Connectors"; glyph: "builder"; framed: true; onClicked: builder.manage(builder.prefix) }
            Tool { text: "Open published catalogue ↗"; onClicked: Qt.openUrlExternally("https://autoschematic.sh/catalogue/") }
        }
    }
    Dialog {
        id: removePrefix
        parent: Overlay.overlay; anchors.centerIn: parent; modal: true
        title: "Remove prefix configuration?"
        standardButtons: Dialog.Ok | Dialog.Cancel
        Label { text: builder.prefix + " will be removed from autoschematic.ron. Its files stay on disk."; width: 280; wrapMode: Text.Wrap }
        onAccepted: builder.change("removePrefix",builder.prefix,"")
    }
}
