import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Dialog {
    id: dialog
    property var templates: []
    property string prefix
    property string connector
    signal createFile(string address, string content)
    title: "New file from template"
    modal: true
    anchors.centerIn: parent
    width: Math.min(610, parent.width - 48)
    height: Math.min(480, parent.height - 64)
    standardButtons: Dialog.Ok | Dialog.Cancel
    function choose(prefixName, connectorName, items) {
        prefix = prefixName
        connector = connectorName
        templates = items
        choices.currentIndex = 0
        pathField.text = items[0].path
        open()
    }
    onOpened: {
        const ok = standardButton(Dialog.Ok)
        ok.text = "Create file"
        ok.enabled = Qt.binding(() => pathField.text.trim().length > 0)
    }
    onAccepted: createFile(pathField.text.trim(), templates[choices.currentIndex].content)
    ColumnLayout {
        anchors.fill: parent
        Label { text: dialog.prefix + " / " + dialog.connector; color: Theme.secondary }
        ComboBox {
            id: choices; Layout.fillWidth: true
            model: dialog.templates; textRole: "path"
            Accessible.name: "Connector template"
            onActivated: index => pathField.text = dialog.templates[index].path
        }
        Label { text: "File path within prefix"; color: Theme.secondary; Layout.topMargin: 6 }
        TextField {
            id: pathField; Layout.fillWidth: true
            Accessible.name: "File path within prefix"; selectByMouse: true
            font.family: Theme.mono
        }
        ScrollView {
            Layout.fillWidth: true; Layout.fillHeight: true
            TextArea {
                text: dialog.templates[choices.currentIndex]?.content ?? ""
                readOnly: true; selectByMouse: true; textFormat: TextEdit.PlainText
                font.family: Theme.mono; font.pixelSize: 12; color: Theme.ink
                background: Rectangle { color: Theme.paper }
            }
        }
    }
}
