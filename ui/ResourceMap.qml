import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import batik

ColumnLayout {
    id: map
    spacing: 0
    property var snapshot: null
    property string selectedPath: ""
    property var history: []
    property bool scanning: false
    property string failure: ""
    property string missingPath: ""
    property double updated: 0
    readonly property var ids: new Map((snapshot?.nodes ?? []).map((node, i) => [node.path, i]))
    readonly property int selectedId: ids.get(selectedPath) ?? -1
    readonly property var node: selectedId >= 0 ? snapshot.nodes[selectedId] : null
    readonly property var evidenceRows: {
        if (!node) return []
        const result = []
        function add(ids, upstream) {
            const title = upstream ? "Reads from" : "Used by"
            for (const id of ids) {
                const edge = snapshot.links[id]
                result.push({title, edge, peer: upstream ? edge.producer : edge.consumer})
            }
        }
        add(node.inputs, true)
        add(node.consumers, false)
        for (const note of node.notes) result.push({title: "Needs review", note})
        return result
    }
    signal definitionRequested(string path, string stamp, int line)

    function reset() {
        Backend.cancelMap()
        scanning = false
        snapshot = null
        selectedPath = ""
        history = []
        failure = ""
        missingPath = ""
        updated = 0
        issues.close()
    }
    function refresh() {
        const result = JSON.parse(Backend.scanMap())
        failure = result.error ?? ""
        scanning = !result.error
    }
    function enter(path) {
        missingPath = ""
        if (path && path !== selectedPath) {
            if (node) history = [...history, selectedPath]
            selectedPath = path
        }
        refresh()
    }
    function choose(id) {
        const next = snapshot?.nodes[id]?.path
        if (!next || next === selectedPath) return
        missingPath = ""
        if (node) history = [...history, selectedPath]
        selectedPath = next
    }
    function back() {
        if (!history.length) return
        selectedPath = history[history.length - 1]
        history = history.slice(0, -1)
    }
    function open(id, line = 0) {
        const source = snapshot?.nodes[id]
        if (source?.stamp) definitionRequested(source.path, source.stamp, line || 0)
    }
    onSelectedPathChanged: evidence.positionViewAtBeginning()
    Timer {
        running: map.scanning
        interval: 75
        repeat: true
        onTriggered: {
            const response = Backend.pollMap()
            if (!response) return
            const result = JSON.parse(response)
            map.scanning = false
            if (result.error) { map.failure = result.error; return }
            map.snapshot = result.data
            map.updated = Date.now()
            map.history = map.history.filter(p => map.ids.has(p))
            if (!map.ids.has(map.selectedPath)) {
                map.missingPath = map.selectedPath
                const first = result.data.groups[0]?.[0] ?? result.data.isolated[0]
                map.selectedPath = result.data.nodes[first]?.path ?? ""
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 16; Layout.rightMargin: 12
        Layout.preferredHeight: 45
        spacing: 8
        Glyph { shape: "map"; ink: Theme.accent }
        Label {
            text: "Resource map"; color: Theme.ink; font.pixelSize: 14; font.weight: Font.DemiBold
            Layout.fillWidth: true
        }
        Label {
            visible: map.width >= 560
            text: map.scanning ? "Scanning working tree…" : map.updated ? "Working tree · " + Qt.formatTime(new Date(map.updated), "hh:mm:ss") : ""
            color: Theme.muted; font.pixelSize: 11
        }
        Tool {
            visible: (map.snapshot?.issues.length ?? 0) > 0
            text: (map.snapshot?.issues.length ?? 0) + (map.snapshot?.issues.length === 1 ? " scan issue" : " scan issues")
            framed: true; onClicked: issues.open()
        }
        Tool { glyph: "refresh"; hint: "Refresh resource map (F5)"; enabled: !map.scanning; onClicked: map.refresh() }
    }
    Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
    Label {
        visible: !!map.failure || !!map.missingPath
        Layout.fillWidth: true; Layout.margins: 16
        text: map.failure || ("File outside this scan · " + map.missingPath)
        textFormat: Text.PlainText; wrapMode: Text.WrapAnywhere; color: Theme.warning
    }
    ListView {
        id: evidence
        Layout.fillWidth: true; Layout.fillHeight: true
        visible: !!map.node
        clip: true; boundsBehavior: Flickable.StopAtBounds
        model: map.evidenceRows
        ScrollBar.vertical: ScrollBar {}
        header: ColumnLayout {
            width: evidence.width
            spacing: 0
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 18; Layout.rightMargin: 16
                Layout.topMargin: 18
                spacing: 6
                Tool { visible: map.history.length > 0; glyph: "back"; hint: "Previous map resource"; onClicked: map.back() }
                Label {
                    Layout.fillWidth: true; color: Theme.ink
                    text: map.selectedPath.split("/").pop(); textFormat: Text.PlainText; elide: Text.ElideMiddle
                    font.pixelSize: 21; font.weight: Font.DemiBold
                }
                Tool {
                    text: "Open file"; framed: true; enabled: !!map.node?.stamp
                    hint: enabled ? "Open working-tree definition" : "No readable working-tree definition"
                    onClicked: map.open(map.selectedId)
                }
            }
            TextEdit {
                Layout.fillWidth: true; Layout.leftMargin: 20; Layout.rightMargin: 18; Layout.topMargin: 4
                text: map.selectedPath; textFormat: TextEdit.PlainText; wrapMode: TextEdit.WrapAnywhere
                readOnly: true; selectByMouse: true; selectionColor: Theme.selected; selectedTextColor: Theme.ink
                color: Theme.secondary; font.family: Theme.mono; font.pixelSize: 11
            }
            Label {
                Layout.fillWidth: true; Layout.leftMargin: 20; Layout.rightMargin: 18; Layout.topMargin: 5
                visible: !!map.node && (!map.node.stamp || map.node.outputs.length > 0)
                text: (map.node && !map.node.stamp ? "Definition unavailable  ·  " : "") +
                      (map.node?.outputs.length ? "Recorded outputs   " + map.node.outputs.join(", ") : "No recorded outputs")
                textFormat: Text.PlainText; wrapMode: Text.WrapAnywhere; color: Theme.muted; font.pixelSize: 12
            }
            Neighborhood {
                visible: (map.node?.inputs.length ?? 0) + (map.node?.consumers.length ?? 0) > 0
                Layout.fillWidth: true; Layout.margins: 18; Layout.bottomMargin: 5
                snapshot: map.snapshot; selectedId: map.selectedId
                onChosen: id => map.choose(id)
            }
            Label {
                visible: !!map.node && !map.node.inputs.length && !map.node.consumers.length
                Layout.fillWidth: true; Layout.margins: 20
                text: "No connections found for this file. The map follows out:// references and whole string values that match recorded outputs."
                wrapMode: Text.WordWrap; color: Theme.muted; font.pixelSize: 13
            }
        }
        delegate: ColumnLayout {
            id: row
            required property var modelData
            required property int index
            readonly property var edge: modelData.edge
            readonly property var finding: modelData.note
            readonly property var peer: edge ? map.snapshot.nodes[modelData.peer] : null
            readonly property int sourceId: edge ? edge.consumer : map.selectedId
            readonly property int line: (edge || finding).line ?? 0
            width: evidence.width
            spacing: 0
            Label {
                visible: row.index === 0 || map.evidenceRows[row.index - 1]?.title !== row.modelData.title
                Layout.fillWidth: true; Layout.leftMargin: 20; Layout.topMargin: 14; Layout.bottomMargin: 7
                text: row.modelData.title
                color: Theme.ink; font.pixelSize: 14; font.weight: Font.DemiBold
            }
            Rectangle { Layout.fillWidth: true; Layout.leftMargin: 20; Layout.rightMargin: 18; implicitHeight: 1; color: Theme.line }
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 20; Layout.rightMargin: 16; Layout.topMargin: 7
                spacing: 6
                Label {
                    Layout.fillWidth: true
                    text: row.edge ? row.edge.key + "   →   " + row.edge.field : row.finding.field
                    textFormat: Text.PlainText; wrapMode: Text.WrapAnywhere
                    color: Theme.ink; font.family: Theme.mono; font.pixelSize: 12; font.weight: Font.DemiBold
                }
                Tool {
                    text: row.line ? "Line " + row.line + " ↗" : "Open use ↗"
                    hint: "Open the field in " + (map.snapshot?.nodes[row.sourceId]?.path ?? "")
                    enabled: !!map.snapshot?.nodes[row.sourceId]?.stamp
                    onClicked: map.open(row.sourceId, row.line)
                }
            }
            TextEdit {
                Layout.fillWidth: true; Layout.leftMargin: 20; Layout.rightMargin: 20
                text: row.edge ? (row.edge.declared ? "Declared reference" : "Exact value match") + "  ·  " + row.edge.evidence +
                       (row.edge.declared && !row.edge.recorded ? "  ·  Output unrecorded" : "") : row.finding.message
                textFormat: TextEdit.PlainText; wrapMode: TextEdit.WrapAnywhere
                readOnly: true; selectByMouse: true; selectionColor: Theme.selected; selectedTextColor: Theme.ink
                color: !row.edge || !row.edge.recorded ? Theme.warning : row.edge.declared ? Theme.accent : Theme.link
                font.pixelSize: 12
                Layout.bottomMargin: row.edge ? 1 : 10
            }
            ItemDelegate {
                id: peerLink
                visible: !!row.peer
                Layout.fillWidth: true; Layout.leftMargin: 16; Layout.rightMargin: 16; Layout.bottomMargin: 4
                implicitHeight: 28; leftPadding: 4; rightPadding: 4; topPadding: 0; bottomPadding: 0
                hoverEnabled: true
                Accessible.name: "Focus " + (row.peer?.path ?? "")
                onClicked: map.choose(row.modelData.peer)
                background: Rectangle { color: peerLink.hovered || peerLink.visualFocus ? Theme.hover : "transparent"; radius: 2 }
                contentItem: RowLayout {
                    spacing: 6
                    Glyph { shape: "file"; Layout.preferredWidth: 12; Layout.preferredHeight: 12 }
                    Text {
                        Layout.fillWidth: true; text: row.peer?.path ?? ""; textFormat: Text.PlainText; elide: Text.ElideMiddle
                        color: Theme.secondary; font.family: Theme.mono; font.pixelSize: 11
                    }
                    Glyph { shape: "right"; Layout.preferredWidth: 12; Layout.preferredHeight: 12 }
                }
                ToolTip.visible: hovered; ToolTip.delay: 550; ToolTip.text: Accessible.name
            }
        }
    }
    Item {
        visible: !map.node
        Layout.fillWidth: true; Layout.fillHeight: true
        ColumnLayout {
            anchors.centerIn: parent; width: Math.min(parent.width - 48, 380)
            spacing: 9
            Label {
                Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter
                text: map.scanning ? "Scanning working tree…" : map.failure ? "Scan unavailable" : "No definitions to map"
                font.pixelSize: 18; font.weight: Font.DemiBold; color: Theme.ink
            }
            Label {
                visible: !map.scanning && !map.failure; Layout.fillWidth: true
                text: "Import a resource or add a RON, YAML, or JSON definition under a configured prefix, then refresh the map."
                wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: Theme.secondary
            }
        }
    }
    Dialog {
        id: issues
        parent: Overlay.overlay; anchors.centerIn: parent
        width: Math.min(640, parent.width - 40); height: Math.min(420, parent.height - 60)
        modal: true; title: "Resource map scan issues"; standardButtons: Dialog.Close
        contentItem: ListView {
            id: issueList
            clip: true; spacing: 12; model: map.snapshot?.issues ?? []
            ScrollBar.vertical: ScrollBar {}
            delegate: Label {
                required property string modelData
                width: issueList.width - 12; text: modelData; textFormat: Text.PlainText; wrapMode: Text.WrapAnywhere
                color: Theme.secondary; font.family: Theme.mono; font.pixelSize: 12
            }
        }
    }
}
