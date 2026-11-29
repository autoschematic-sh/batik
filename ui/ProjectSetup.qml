import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Dialog {
    id: setup
    required property var catalogue
    property string prefix: prefixInput.text.trim()
    property var selection: ["k8s"]
    title: "New project"
    modal: true
    anchors.centerIn: parent
    width: 420
    standardButtons: Dialog.Cancel | Dialog.Ok
    onOpened: {
        const ok = standardButton(Dialog.Ok)
        ok.text = "Choose folder…"
        ok.enabled = Qt.binding(() => setup.prefix.length > 0 && setup.selection.length > 0)
    }
    ColumnLayout {
        anchors.fill: parent
        spacing: 8
        Label { text: "Prefix"; color: Theme.secondary }
        TextField {
            id: prefixInput
            text: "infra"
            Layout.fillWidth: true
            selectByMouse: true
            Accessible.name: "Project prefix"
        }
        Label { text: "Connectors"; color: Theme.secondary; Layout.topMargin: 7 }
        Repeater {
            model: setup.catalogue
            CheckBox {
                required property var modelData
                Layout.preferredHeight: 30
                text: modelData[1]
                checked: setup.selection.includes(modelData[0])
                onToggled: setup.selection = checked ? [...setup.selection, modelData[0]] : setup.selection.filter(id => id !== modelData[0])
            }
        }
    }
}
