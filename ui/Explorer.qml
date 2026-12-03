import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: explorer
    spacing: 0
    required property bool remote
    required property var prefixes
    required property string selectedPath
    required property var filesystem
    property var kinds: ({})
    signal filesShown(var paths)
    property var addresses: []
    property var remoteDirs: ({})
    required property var actionsForRow
    property var menuActions: []
    property var localOnly: Object.create(null)
    property var localDirs: Object.create(null)
    property var localExpanded: new Set()
    property var remoteExpanded: new Set()
    readonly property var expanded: remote ? remoteExpanded : localExpanded
    property string emptyMessage: ""
    signal chosen(string path)
    signal problem(string message)

    function entries(path) {
        if (remote)
            return remoteDirs[path] || []
        if (localDirs[path])
            return localDirs[path]
        const r = JSON.parse(filesystem.children(path))
        if (r.error) {
            problem(r.error)
            return []
        }
        localDirs[path] = r.data
        return r.data
    }
    function compact(entry) {
        let path = entry.path, name = entry.name
        while (remote || !Object.prototype.hasOwnProperty.call(prefixes, path)) {
            let child
            if (remote) {
                const group = remoteDirs[path] || []
                child = group.length === 1 && group[0].directory ? group[0].name : ""
            } else {
                if (localOnly[path] === undefined)
                    localOnly[path] = filesystem.onlyFolder(path)
                child = localOnly[path]
            }
            if (!child)
                break
            name += "/" + child
            path += "/" + child
        }
        return {
            name,
            path
        }
    }
    function collect(path, level, rows) {
        for (const entry of entries(path)) {
            const e = entry.directory ? compact(entry) : entry
            const opened = entry.directory && expanded.has(e.path)
            rows.push({
                name: e.name,
                path: e.path,
                directory: entry.directory,
                level,
                opened
            })
            if (opened)
                collect(e.path, level + 1, rows)
        }
    }
    function expandChain(path) {
        while (true) {
            expanded.add(path)
            const children = entries(path)
            if (children.length !== 1 || !children[0].directory)
                return
            path = compact(children[0]).path
        }
    }
    function expandRootChain() {
        const roots = entries("")
        if (roots.length === 1 && roots[0].directory)
            expandChain(compact(roots[0]).path)
    }
    function context(index, parent, x, y) {
        if (index < 0 || index >= items.count)
            return
        list.currentIndex = index
        const node = items.get(index)
        const actions = actionsForRow(node.path, node.directory)
        menuActions = actions
        if (menuActions.length)
            rowMenu.popup(parent, x, y)
    }
    FontMetrics {
        id: menuMetrics
        font: rowMenu.font
    }
    WorkbenchMenu {
        id: rowMenu
        implicitWidth: Math.min((explorer.Window.window?.width ?? 640) - 32, explorer.menuActions.reduce((width, action) => Math.max(width, menuMetrics.advanceWidth(action.label) + 32), 180))
        Repeater {
            model: explorer.menuActions
            MenuItem {
                required property var modelData
                leftPadding: 14; rightPadding: 14; topPadding: 7; bottomPadding: 7
                text: modelData.label
                onTriggered: modelData.run()
            }
        }
    }
    function rebuild() {
        const selected = list.currentIndex >= 0 && list.currentIndex < items.count ? items.get(list.currentIndex).path : ""
        const rows = []
        if (remote && filter.text.length) {
            const query = filter.text.toLowerCase()
            for (const p of addresses)
                if (p.toLowerCase().includes(query))
                    rows.push({
                        name: p,
                        path: p,
                        directory: false,
                        level: 0,
                        opened: false
                    })
        } else {
            collect("", 0, rows)
        }
        if (!remote) filesShown(rows.filter(r => !r.directory).map(r => r.path))
        // Keep unchanged delegates alive, including the row handling this click.
        // A model reset destroys them and briefly blanks the whole tree.
        for (let i = 0; i < rows.length; ++i) {
            const row = rows[i]
            if (i < items.count && items.get(i).path !== row.path) {
                let existing = i + 1
                while (existing < items.count && items.get(existing).path !== row.path) ++existing
                if (existing < items.count) items.move(existing, i, 1)
                else items.insert(i, row)
            } else if (i === items.count) items.append(row)
            for (const key of Object.keys(row))
                if (items.get(i)[key] !== row[key]) items.setProperty(i, key, row[key])
        }
        if (items.count > rows.length) items.remove(rows.length, items.count - rows.length)
        list.currentIndex = rows.findIndex(e => e.path === selected)
    }
    function refreshFiles() {
        localDirs = Object.create(null)
        localOnly = Object.create(null)
        rebuild()
    }
    function resetTree() {
        localDirs = Object.create(null)
        localOnly = Object.create(null)
        remoteExpanded = new Set()
        if (!remote && !expanded.size)
            expandRootChain()
        filter.clear()
        rebuild()
        list.positionViewAtBeginning()
    }
    function setAddresses(paths) {
        const dirs = Object.create(null)
        dirs[""] = []
        for (const p of paths) {
            const parts = p.split("/")
            let parentPath = ""
            for (let i = 0; i < parts.length; ++i) {
                const path = parentPath ? parentPath + "/" + parts[i] : parts[i]
                const folder = i < parts.length - 1
                if (!folder || dirs[path] === undefined) {
                    dirs[parentPath].push({
                        name: parts[i],
                        path: path,
                        directory: folder
                    })
                    if (folder)
                        dirs[path] = []
                }
                parentPath = path
            }
        }
        for (const group of Object.values(dirs))
            group.sort((a, b) => Number(b.directory) - Number(a.directory) || a.name.localeCompare(b.name))
        remoteDirs = dirs
        addresses = paths
        if (!expanded.size)
            expandRootChain()
        rebuild()
    }
    function reveal(path) {
        const pieces = path.split("/")
        for (let i = 1; i < pieces.length; ++i)
            expanded.add(pieces.slice(0, i).join("/"))
        rebuild()
        for (let i = 0; i < items.count; i++)
            if (items.get(i).path === path) {
                list.currentIndex = i
                list.positionViewAtIndex(i, ListView.Contain)
                break
            }
    }
    function revealDirectory(path) {
        if (!remoteDirs[path])
            return
        const end = compact({
            name: "",
            path
        }).path
        expanded.add(end)
        reveal(end)
    }
    function toggle(i) {
        const node = items.get(i)
        const path = node.path
        if (expanded.has(path))
            expanded.delete(path)
        else
            expandChain(path)
        rebuild()
    }
    function activate(i) {
        if (i < 0 || i >= items.count)
            return
        list.currentIndex = i
        const node = items.get(i)
        if (node.directory)
            toggle(i)
        else
            chosen(node.path)
    }

    TextField {
        id: filter
        visible: remote && explorer.addresses.length > 0
        Layout.fillWidth: true
        Layout.leftMargin: 12
        Layout.rightMargin: 12
        Layout.topMargin: 4
        Layout.bottomMargin: 8
        implicitHeight: 27
        placeholderText: "Filter resources…"
        Accessible.name: "Filter remote resources"
        color: Theme.ink
        placeholderTextColor: Theme.muted
        font.family: Theme.sans
        font.pixelSize: 12
        background: Rectangle {
            color: Theme.paper
            border.color: filter.activeFocus ? Theme.accent : Theme.line
            radius: 2
        }
        onTextChanged: explorer.rebuild()
        onAccepted: {
            list.forceActiveFocus()
            explorer.activate(0)
        }
    }
    ListModel {
        id: items
    }
    ListView {
        id: list
        objectName: "fileTree"
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        model: items
        keyNavigationEnabled: true
        keyNavigationWraps: false
        activeFocusOnTab: true
        ScrollBar.vertical: ScrollBar {}
        Keys.onReturnPressed: explorer.activate(currentIndex)
        Keys.onSpacePressed: explorer.activate(currentIndex)
        Keys.onRightPressed: {
            if (currentIndex < 0)
                return
            const node = items.get(currentIndex)
            if (node.directory && !node.opened)
                explorer.toggle(currentIndex)
            else if (node.directory && currentIndex + 1 < items.count && items.get(currentIndex + 1).level > node.level)
                currentIndex++
        }
        Keys.onLeftPressed: {
            if (currentIndex < 0)
                return
            const node = items.get(currentIndex)
            if (node.opened)
                explorer.toggle(currentIndex)
            else
                for (let i = currentIndex - 1; i >= 0; --i)
                    if (items.get(i).level < node.level) {
                        currentIndex = i
                        break
                    }
        }
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers & Qt.ShiftModifier)) {
                if (currentItem)
                    explorer.context(currentIndex, currentItem, 16, currentItem.height)
                event.accepted = true
            }
        }
        delegate: ItemDelegate {
            id: row
            required property int index
            required property string name
            required property string path
            required property bool directory
            required property bool opened
            required property int level
            readonly property bool prefixFolder: !explorer.remote && directory && Object.prototype.hasOwnProperty.call(explorer.prefixes, path)
            readonly property string kind: explorer.remote ? "Resource" : explorer.kinds[path] || ""
            readonly property bool claimed: !!kind && kind !== "None"
            readonly property bool picked: path === explorer.selectedPath
            width: list.width
            height: 26
            topPadding: 0
            bottomPadding: 0
            TapHandler {
                acceptedButtons: Qt.RightButton
                onTapped: point => explorer.context(row.index, row, point.position.x, point.position.y)
            }
            leftPadding: 12 + 13 * level
            rightPadding: 10
            hoverEnabled: true
            Accessible.name: name
            onClicked: {
                list.forceActiveFocus()
                explorer.activate(index)
            }
            background: Rectangle {
                color: row.picked ? Theme.selected : row.hovered ? Theme.hover : "transparent"
                border.width: list.activeFocus && list.currentIndex === row.index ? 1 : 0
                border.color: Theme.low
                Rectangle {
                    width: 2
                    height: parent.height
                    visible: row.picked
                    color: Theme.accent
                }
            }
            contentItem: RowLayout {
                spacing: 5
                Glyph {
                    Layout.preferredWidth: 11
                    Layout.preferredHeight: 11
                    shape: row.directory ? (row.opened ? "down" : "right") : ""
                }
                Glyph {
                    Layout.preferredWidth: 15
                    Layout.preferredHeight: 15
                    shape: row.prefixFolder ? "prefix" : row.directory ? "folder" : row.kind === "Resource" ? "resource" : row.claimed ? "builder" : "file"
                    ink: row.prefixFolder ? Theme.accent : row.claimed && !row.directory ? Theme.link : Theme.muted
                }
                Text {
                    text: row.name
                    textFormat: Text.PlainText
                    verticalAlignment: Text.AlignVCenter
                    color: row.picked ? Theme.ink : Theme.secondary
                    font.family: Theme.sans
                    font.pixelSize: 12
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                }
            }
            ToolTip.visible: hovered && (name.length > 26 || explorer.remote)
            ToolTip.delay: 700
            ToolTip.text: path
        }
        Text {
            visible: items.count === 0
            anchors {
                left: parent.left
                right: parent.right
                top: parent.top
                margins: 18
            }
            text: filter.text ? "No matching resources" : explorer.emptyMessage
            color: Theme.muted
            wrapMode: Text.WordWrap
            font.family: Theme.sans
            font.pixelSize: 12
        }
    }
}
