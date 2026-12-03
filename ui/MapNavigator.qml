import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: nav
    required property var snapshot
    required property int selectedId
    signal chosen(int nodeId)
    spacing: 0
    property var expanded: new Set()
    property bool reviewOnly: false
    function needsReview(node) { return node.notes.length > 0 || node.inputs.some(i => !snapshot.links[i].recorded) }
    readonly property int reviewCount: snapshot?.nodes.filter(needsReview).length ?? 0
    readonly property string query: filter.text.trim().toLowerCase()
    readonly property var rows: {
        const result = []
        if (!snapshot) return result
        function add(members, key, label) {
            const matches = query || reviewOnly ? members.filter(id => {
                const n = snapshot.nodes[id]
                return n.path.toLowerCase().includes(query) && (!reviewOnly || needsReview(n))
            }) : members
            if (!matches.length) return
            const open = !!query || reviewOnly || expanded.has(key)
            result.push({group: true, key, label, scope: key ? snapshot.nodes[members[0]].prefix : "", count: matches.length, open})
            if (open) {
                for (const id of matches) {
                    const n = snapshot.nodes[id]
                    result.push({group: false, nodeId: id, label: n.path.split("/").pop(), path: n.path})
                }
            }
        }
        for (const group of snapshot.groups) {
            const path = snapshot.nodes[group[0]].path
            add(group, path, path.split("/").pop().replace(/\.[^.]+$/, ""))
        }
        add(snapshot.isolated, "", "Unlinked files")
        return result
    }

    function reveal() {
        if (selectedId < 0 || !snapshot) return
        const group = snapshot.groups.find(g => g.includes(selectedId))
        const key = group ? snapshot.nodes[group[0]].path : ""
        if (!expanded.has(key)) {
            const next = new Set(expanded)
            next.add(key)
            expanded = next
        }
        Qt.callLater(() => {
            const index = rows.findIndex(row => row.nodeId === selectedId)
            if (index >= 0) {
                list.currentIndex = index
                list.positionViewAtIndex(index, ListView.Contain)
            }
        })
    }
    onSelectedIdChanged: reveal()
    onSnapshotChanged: Qt.callLater(reveal)
    function reset() {
        filter.clear()
        reviewOnly = false
        expanded = new Set()
    }
    function activate(index) {
        const row = rows[index]
        if (!row) return
        if (!row.group) {
            chosen(row.nodeId)
            return
        }
        if (query || reviewOnly) return
        const next = new Set(expanded)
        if (row.open) next.delete(row.key)
        else next.add(row.key)
        expanded = next
        list.currentIndex = index
    }
    RowLayout {
        Layout.fillWidth: true
        Layout.margins: 10
        spacing: 4
        TextField {
            id: filter
            Layout.fillWidth: true
            implicitHeight: 29
            placeholderText: "Filter by name or path…"
            Accessible.name: "Filter resource map"
            color: Theme.ink
            placeholderTextColor: Theme.muted
            font.pixelSize: 12
            background: Rectangle {
                color: Theme.paper
                border.color: filter.activeFocus ? Theme.accent : Theme.line
                radius: 3
            }
            onAccepted: {
                const index = nav.rows.findIndex(r => !r.group)
                if (index >= 0) {
                    list.forceActiveFocus()
                    nav.activate(index)
                }
            }
            Keys.onEscapePressed: clear()
        }
        Tool { glyph: "close"; hint: "Clear filter"; visible: filter.text.length > 0; onClicked: filter.clear() }
    }
    RowLayout {
        Layout.fillWidth: true; Layout.leftMargin: 14; Layout.rightMargin: 6; Layout.bottomMargin: 6
        Label {
            Layout.fillWidth: true; elide: Text.ElideRight
            text: nav.snapshot ? nav.snapshot.groups.length + (nav.snapshot.groups.length === 1 ? " connected group" : " connected groups") : ""
            color: Theme.muted; font.pixelSize: 11
        }
        Tool {
            visible: nav.reviewCount > 0 || nav.reviewOnly
            text: nav.reviewCount + " to review"; active: nav.reviewOnly; framed: true; implicitHeight: 24
            hint: "Filter files with unresolved references, competing matches, or scan issues"
            onClicked: nav.reviewOnly = !nav.reviewOnly
        }
    }
    ListView {
        id: list
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        model: nav.rows
        activeFocusOnTab: true
        keyNavigationEnabled: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar {}
        Keys.onReturnPressed: nav.activate(currentIndex)
        Keys.onSpacePressed: nav.activate(currentIndex)
        Keys.onRightPressed: {
            const row = nav.rows[currentIndex]
            if (row?.group && !row.open) nav.activate(currentIndex)
            else if (row?.group && currentIndex + 1 < count) ++currentIndex
        }
        Keys.onLeftPressed: {
            const row = nav.rows[currentIndex]
            if (row?.group && row.open) nav.activate(currentIndex)
            else if (row && !row.group)
                for (let i = currentIndex - 1; i >= 0; --i)
                    if (nav.rows[i].group) { currentIndex = i; break }
        }
        delegate: ItemDelegate {
            id: item
            required property var modelData
            required property int index
            readonly property bool picked: !modelData.group && modelData.nodeId === nav.selectedId
            width: list.width
            height: modelData.group ? 32 : 42
            leftPadding: modelData.group ? 12 : 26
            rightPadding: 12
            hoverEnabled: true
            Accessible.name: modelData.group ? modelData.label + ", " + modelData.count + " files" : modelData.path
            onClicked: { list.forceActiveFocus(); list.currentIndex = index; nav.activate(index) }
            background: Rectangle {
                color: item.picked ? Theme.selected : item.hovered ? Theme.hover : "transparent"
                border.width: list.activeFocus && list.currentIndex === item.index ? 1 : 0
                border.color: Theme.low
                Rectangle { width: 2; height: parent.height; visible: item.picked; color: Theme.accent }
            }
            contentItem: RowLayout {
                spacing: 7
                Glyph {
                    Layout.preferredWidth: 13; Layout.preferredHeight: 13
                    shape: item.modelData.group ? (item.modelData.open ? "down" : "right") : "file"
                    ink: item.picked ? Theme.accent : Theme.muted
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 1
                    Text {
                        Layout.fillWidth: true
                        text: item.modelData.label; textFormat: Text.PlainText
                        elide: Text.ElideMiddle; color: Theme.ink
                        font.pixelSize: 12; font.weight: item.modelData.group ? Font.DemiBold : Font.Normal
                    }
                    Text {
                        visible: !item.modelData.group
                        Layout.fillWidth: true
                        text: item.modelData.group ? "" : item.modelData.path.split("/").slice(0, -1).join("/") || "/"
                        textFormat: Text.PlainText; elide: Text.ElideMiddle
                        color: Theme.muted; font.family: Theme.mono; font.pixelSize: 10
                    }
                }
                Label {
                    visible: !!item.modelData.scope; Layout.maximumWidth: nav.width * 0.42
                    text: item.modelData.scope ?? ""; textFormat: Text.PlainText; elide: Text.ElideMiddle
                    color: Theme.muted; font.family: Theme.mono; font.pixelSize: 10
                }
                Label { visible: item.modelData.group; text: item.modelData.count ?? ""; color: Theme.muted; font.pixelSize: 11 }
            }
            ToolTip.visible: hovered && (!modelData.group || !!modelData.key)
            ToolTip.delay: 600
            ToolTip.text: modelData.path ?? modelData.key ?? ""
        }
        Label {
            anchors { top: parent.top; left: parent.left; right: parent.right; margins: 14 }
            visible: (nav.query.length > 0 || nav.reviewOnly) && !list.count
            text: "No matching files"; color: Theme.muted
        }
    }
}
