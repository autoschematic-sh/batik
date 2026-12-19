pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ScrollView {
    id: manager
    required property var prefixes
    required property var catalogue
    required property var installations
    required property bool installing
    property string prefix: ""
    property string configError: ""
    readonly property var names: Object.keys(prefixes).sort()
    readonly property var configured: prefixes[prefix] || []
    readonly property var available: catalogue.filter(id => !configured.includes(id))
    signal change(string action, string prefix, string connector)
    signal loadContexts(string prefix)
    signal setContext(string prefix,string context)
    function showContexts(data,error) {
        kubeDialog.values = data?.contexts || []
        kubeDialog.original = data?.current || ""
        kubeDialog.error = error
        kubeDialog.sources = data?.sources || []
        kubeDialog.forPrefix = prefix
        kubeDialog.open()
    }
    signal install()
    signal openConfig()
    clip: true
    contentWidth: availableWidth
    onNamesChanged: if (!names.includes(prefix)) prefix = names[0] || ""
    ColumnLayout {
        width: manager.availableWidth
        spacing: 16
        ColumnLayout {
            Layout.fillWidth: true; Layout.margins: 28; spacing: 16
            Label { text: "Manage Connectors"; font.pixelSize: 24; color: Theme.ink }
            Label {
                Layout.fillWidth: true; wrapMode: Text.Wrap
                text: "Configure connectors per prefix and install missing packages for this project."
                color: Theme.secondary
            }
            Label {
                visible: !!manager.configError || !manager.names.length
                text: manager.configError ? "Fix autoschematic.ron before managing connectors." : "Create a prefix in Prefix builder to get started."
                color: Theme.warning; wrapMode: Text.Wrap; Layout.fillWidth: true
            }
            Tool { visible: !!manager.configError; text: "Open autoschematic.ron"; onClicked: manager.openConfig() }
            WorkbenchCombo {
                Layout.fillWidth: true; Layout.maximumWidth: 480
                enabled: !manager.installing && !manager.configError
                model: manager.names; currentIndex: manager.names.indexOf(manager.prefix)
                Accessible.name: "Connector prefix"
                onActivated: i => manager.prefix = manager.names[i]
            }
            Label { text: "Configured connectors"; color: Theme.ink; font.bold: true; visible: !!manager.prefix }
            Label { text: "No connectors configured"; color: Theme.muted; visible: !!manager.prefix && !manager.configured.length }
            Repeater {
                model: manager.configured
                Rectangle {
                    id: connector
                    required property string modelData
                    readonly property var availability: manager.installations[manager.prefix]?.[modelData]
                    Layout.fillWidth: true; implicitHeight: 68; color: Theme.sidebar; radius: 4
                    RowLayout {
                        anchors.fill: parent; anchors.margins: 14; spacing: 14
                        Glyph { shape: "builder"; ink: connector.availability?.installed ? Theme.accent : Theme.warning }
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 3
                            Label { text: connector.modelData; color: Theme.ink; Layout.fillWidth: true; elide: Text.ElideMiddle }
                            Label {
                                text: !connector.availability ? "Checking…" : connector.availability.installed ? "Available" : "Missing"
                                color: connector.availability && !connector.availability.installed ? Theme.warning : Theme.muted
                                font.pixelSize: 12
                            }
                        }
                        Tool {
                            text: "Context…"; visible: connector.modelData === "k8s"
                            enabled: !manager.installing
                            onClicked: manager.loadContexts(manager.prefix)
                        }
                        Tool {
                            text: "Remove"; hint: "Remove connector from this prefix"; framed: true
                            enabled: !manager.installing
                            onClicked: { removal.name = connector.modelData; removal.prefix = manager.prefix; removal.open() }
                        }
                    }
                }
            }
            Tool {
                text: manager.installing ? "Installing…" : "Install project connectors"; glyph: "cloud"; framed: true
                visible: manager.names.length > 0
                enabled: !manager.installing && !manager.configError && Object.values(manager.installations).some(group => Object.values(group).some(s => !s.installed && s.installable))
                onClicked: manager.install()
            }
            Label { text: "Connector catalogue"; color: Theme.ink; font.bold: true; visible: !!manager.prefix }
            RowLayout {
                Layout.fillWidth: true; visible: !!manager.prefix && manager.available.length > 0
                WorkbenchCombo { id: packages; Layout.fillWidth: true; model: manager.available; Accessible.name: "Catalogue connector"; enabled: !manager.installing }
                Tool { text: "Add connector"; glyph: "plus"; framed: true; enabled: !manager.installing; onClicked: manager.change("addConnector",manager.prefix,packages.currentText) }
            }
            Tool { text: "Open published catalogue ↗"; onClicked: Qt.openUrlExternally("https://autoschematic.sh/catalogue/") }
        }
    }
    Dialog {
        id: kubeDialog
        property var values: []
        property var sources: []
        property string original
        property string error
        property string forPrefix
        parent: Overlay.overlay; anchors.centerIn: parent; modal: true
        width: Math.min(410, parent ? parent.width - 20 : 390)
        title: "Kubernetes context"; standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: {
            selector.currentIndex = Math.max(0,values.indexOf(original) + 1)
            standardButton(Dialog.Ok).enabled = !error
        }
        onAccepted: manager.setContext(forPrefix,values[selector.currentIndex-1] || "")
        ColumnLayout {
            width: parent.width
            Label { Layout.fillWidth: true; text: kubeDialog.error || kubeDialog.sources.join("\n"); visible: !!text; textFormat: Text.PlainText; color: kubeDialog.error ? Theme.warning : Theme.secondary; wrapMode: Text.WrapAnywhere }
            WorkbenchCombo { id: selector; Layout.fillWidth: true; visible: !kubeDialog.error; model: ["Use kubeconfig default",...kubeDialog.values]; Accessible.name: "Kubernetes context" }
        }
    }
    Dialog {
        id: removal
        property string name: ""
        property string prefix: ""
        parent: Overlay.overlay; anchors.centerIn: parent; modal: true
        title: "Remove connector?"; standardButtons: Dialog.Ok | Dialog.Cancel
        Label { width: 320; wrapMode: Text.Wrap; color: Theme.ink; text: removal.name + " will be removed from " + removal.prefix + " in autoschematic.ron. Installed binaries may be shared by other projects and stay on disk." }
        onAccepted: manager.change("removeConnector",prefix,name)
    }
}
