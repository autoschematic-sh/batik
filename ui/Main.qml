import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtCore
import batik

ApplicationWindow {
    id: win
    required property string startupPath
    width: 1136
    height: 734
    minimumWidth: 720
    minimumHeight: 440
    visible: true
    title: project ? project.name + " — Batik" : "Batik"
    color: Theme.paper
    font.family: Theme.sans
    font.pixelSize: 13
    palette.window: Theme.bar
    palette.windowText: Theme.ink
    palette.text: Theme.ink
    palette.base: Theme.paper
    palette.button: Theme.hover
    palette.buttonText: Theme.ink
    palette.highlight: Theme.selected
    palette.highlightedText: Theme.ink
    palette.mid: Theme.line
    palette.light: Theme.line
    palette.dark: Theme.paper

    Settings {
        id: settings
        location: StandardPaths.writableLocation(StandardPaths.AppConfigLocation) + "/workspace.ini"
        property string history: "[]"
        property string scopes: "{}"
        property string editorCommand: JSON.parse(Backend.editorChoices())[0] || ""
        property bool showExplorer: true
    }
    readonly property var recent: {
        try {
            return JSON.parse(settings.history)
        } catch (_) {
            return []
        }
    }
    property bool picking: false
    property bool creating: false
    property bool outputVisible: false
    property var listings: Object.create(null)
    property string revealAfterList: ""
    property bool importAfterFetch: false
    property var project: null
    property bool remoteTree: false
    property var targets: []
    property int targetIndex: 0
    readonly property var target: targets[targetIndex] || null
    property string filePath: ""
    property string physicalPath: ""
    property string localText: ""
    property string lastLocalPath: "autoschematic.ron"
    property var fetched: null
    property string mode: "Local"
    property string operation: ""
    property string note: ""
    property string listMessage: ""
    property var requestScope: null
    property var listSnapshot: null
    readonly property bool editing: editor.active
    readonly property bool unsaved: editor.unsaved
    property var discardAction: null
    property var afterSave: null
    property var reviewAfterEdit: null
    readonly property var filePrefix: project && filePath !== "autoschematic.ron" ? Object.keys(project.prefixes).find(p => p === "/" || filePath.startsWith(p + "/")) : null
    readonly property var fileConnectors: filePrefix ? project.prefixes[filePrefix] : []
    readonly property string ext: filePath.split(".").pop().toLowerCase()
    readonly property string sourceText: mode === "Remote" && fetched ? fetched.content : localText

    function error(message) {
        errorText.text = message || "The operation failed."
        errorDialog.open()
    }
    function guard(action) {
        if (!unsaved) {
            action()
            return
        }
        discardAction = action
        discardDialog.open()
    }
    function pick(create) {
        if (picking || picker.visible)
            return
        creating = create
        const initial = project ? project.root : recent[0] || ""
        const result = JSON.parse(Backend.pickFolder(picker.title, initial))
        if (result.error)
            error(result.error)
        else if (result.data)
            picking = true
        else
            picker.open()
    }
    function stop() {
        if (operation)
            output.append("Cancelled " + operation + "\n")
        output.append(Backend.cancel())
        operation = ""
        importAfterFetch = false
    }
    function closeProject() {
        stop()
        clearDocument()
        project = null
        targets = []
        listings = Object.create(null)
        output.transcript = ""
        output.resetTerminal()
        outputVisible = false
    }

    function clearDocument() {
        endEditing()
        reviewAfterEdit = null
        filePath = ""
        physicalPath = ""
        localText = ""
        fetched = null
        mode = "Local"
        note = ""
    }
    function endEditing() {
        editor.stop()
    }
    function edit() {
        if (!settings.editorCommand) {
            editorPicker.startEditing = true
            editorPicker.open()
            return
        }
        stop()
        if (mode === "Diff") {
            reviewAfterEdit = fetched.connector
            const disk = JSON.parse(Backend.readFile(filePath))
            if (disk.error) { error(disk.error); return }
            localText = disk.data
            mode = "Local"
        }
        editor.start(filePath, localText, settings.editorCommand)
    }
    function finishEdit() {
        endEditing()
        if (reviewAfterEdit && filePrefix) {
            const connector = reviewAfterEdit
            reviewAfterEdit = null
            compare(connector)
        }
    }
    function runAfterSave() {
        const action = afterSave
        afterSave = null
        if (action) {
            endEditing()
            action()
        }
    }
    function updateTargets(data) {
        const options = []
        for (const prefix of Object.keys(data.prefixes))
            for (const connector of data.prefixes[prefix])
                options.push({prefix, connector, label: prefix + "  /  " + connector})
        const preferred = JSON.parse(settings.scopes)[data.root]
        targets = options
        targetIndex = Math.max(0, options.findIndex(t => JSON.stringify([t.prefix, t.connector]) === preferred))
    }
    function rememberTarget(index) {
        targetIndex = index
        const saved = JSON.parse(settings.scopes)
        saved[project.root] = targetKey()
        settings.scopes = JSON.stringify(saved)
    }
    function openProject(path, create) {
        const r = JSON.parse(create ? Backend.createProject(path, setup.prefix, JSON.stringify(setup.selection)) : Backend.openProject(path))
        if (r.error) {
            error(r.error)
            return
        }
        stop()
        if (!project || project.root !== r.data.root) {
            output.transcript = ""
            output.resetTerminal()
            outputVisible = false
        }
        project = r.data
        listings = Object.create(null)
        settings.history = JSON.stringify([project.root, ...recent.filter(p => p !== project.root)].slice(0, 10))
        settings.sync()
        updateTargets(project)
        remoteTree = false
        lastLocalPath = "autoschematic.ron"
        explorer.localExpanded = new Set()
        clearDocument()
        explorer.resetTree()
        openFile("autoschematic.ron")
        explorer.reveal(filePath)
    }
    function openFile(path) {
        const r = JSON.parse(Backend.readFile(path))
        if (r.error) {
            error(r.error)
            return
        }
        stop()
        clearDocument()
        filePath = path
        lastLocalPath = path
        localText = r.data
        return true
    }
    function switchSource(remote) {
        stop()
        clearDocument()
        remoteTree = remote
        explorer.addresses = []
        explorer.remoteDirs = Object.create(null)
        explorer.resetTree()
        listMessage = ""
        listSnapshot = null
        if (remote && target) {
            const cached = listings[targetKey()]
            if (cached)
                displayListing(cached)
            else
                listRemote()
        } else if (remote)
            listMessage = "No connectors in autoschematic.ron."
        else {
            openFile(lastLocalPath)
            explorer.reveal(filePath)
        }
    }
    function request(kind, prefix, connector, address) {
        output.append("› " + kind + "  " + prefix + " / " + connector + (address ? "  " + address : "") + "\n")
        const r = JSON.parse(Backend.request(kind, prefix, connector, address))
        if (r.error) {
            output.append(r.error + "\n")
            error(r.error)
            return
        }
        requestScope = {prefix, connector}
        operation = kind
        note = ""
    }
    function targetKey() {
        return JSON.stringify([target.prefix, target.connector])
    }
    function displayListing(snapshot) {
        listSnapshot = snapshot
        const paths = snapshot.paths
        listMessage = paths.length ? "" : "No remote resources."
        explorer.setAddresses(paths)
        if (revealAfterList)
            explorer.revealDirectory(revealAfterList)
        revealAfterList = ""
    }
    function listRemote() {
        listMessage = "Loading resources…"
        request("list", target.prefix, target.connector, "")
    }
    function fetchResource(address, importing = false) {
        stop()
        clearDocument()
        importAfterFetch = importing
        physicalPath = address
        request("get", target.prefix, target.connector, address)
    }
    function compare(connector) {
        const addr = filePrefix === "/" ? filePath : filePath.slice(filePrefix.length + 1)
        request("compare", filePrefix, connector, addr)
    }
    function receive() {
        const s = Backend.poll()
        if (!s)
            return
        const r = JSON.parse(s)
        if (r.output)
            output.append(r.output)
        if (!("data" in r) && !("error" in r))
            return
        const scope = requestScope
        const kind = operation
        operation = ""
        if (r.error) {
            if (kind === "list")
                listMessage = "Could not load resources."
            importAfterFetch = false
            output.append(r.error + "\n")
            note = kind === "list" ? "Listing failed" : kind === "templates" ? "Templates unavailable" : "Fetch failed"
            if (!outputVisible) output.terminalSelected = false
            outputVisible = true
            return
        }
        if (kind === "list") {
            listings[targetKey()] = {paths: r.data.paths, time: Date.now()}
            displayListing(listings[targetKey()])
            return
        }
        if (kind === "templates") {
            if (r.data.templates.length) templatePicker.choose(scope.prefix, scope.connector, r.data.templates)
            else note = scope.connector + " has no file templates."
            return
        }
        fetched = Object.assign({}, r.data, scope, {time: Date.now()})
        if (fetched.exists) localText = fetched.local
        if (kind === "get") {
            filePath = fetched.path
            mode = "Remote"
            if (importAfterFetch) {
                importAfterFetch = false
                importFile()
                return
            }
        } else {
            mode = fetched.exists ? "Diff" : "Remote"
        }
        document.rewind()
    }
    function refresh() {
        if (!project)
            return
        if (mode === "Diff" && fetched && filePrefix) {
            compare(fetched.connector)
            return
        }
        if (remoteTree) {
            stop()
            clearDocument()
            if (target)
                listRemote()
        } else {
            const path = filePath || "autoschematic.ron"
            const current = JSON.parse(Backend.openProject(project.root))
            if (current.error) {
                error(current.error)
                return
            }
            if (JSON.stringify(current.data.prefixes) !== JSON.stringify(project.prefixes)) {
                openProject(project.root, false)
                return
            }
            listings = Object.create(null)
            project = current.data
            explorer.refreshFiles()
            openFile(path)
        }
    }
    function save() {
        editor.save()
    }
    function showTerminal() {
        outputVisible = true
        output.showTerminal()
    }
    function importFile() {
        output.append("› import  " + fetched.path + "\n")
        if (fetched.exists) {
            const reason = "File already exists in this project."
            output.append(reason + "\n")
            error(reason)
            return
        }
        const r = JSON.parse(Backend.importFile(fetched.prefix, fetched.connector, physicalPath, fetched.path, fetched.content, JSON.stringify(fetched.outputs || {})))
        if (r.error) {
            output.append(r.error + "\n")
            error(r.error)
            return
        }
        const path = fetched.path
        remoteTree = false
        explorer.resetTree()
        openFile(path)
        explorer.reveal(path)
        note = "Imported to project"
        output.append("Created " + path + "\n")
    }
    function listTarget(index, path = "") {
        rememberTarget(index)
        revealAfterList = path
        delete listings[targetKey()]
        switchSource(true)
    }
    function actionsForRow(path, directory) {
        const actions = []
        if (remoteTree) {
            if (directory)
                return [
                    {
                        label: "Refresh remote list",
                        run: () => guard(() => refresh())
                    }
                ]
            actions.push({
                label: "Inspect remote resource",
                run: () => guard(() => fetchResource(path))
            })
            actions.push({
                label: "Import file into project",
                run: () => guard(() => {
                    if (path === physicalPath && fetched && !operation)
                        importFile()
                    else
                        fetchResource(path, true)
                })
            })
            return actions
        }
        if (!directory)
            actions.push({
                label: "Open file",
                run: () => guard(() => openFile(path))
            })
        for (let i = 0; i < targets.length; ++i) {
            const t = targets[i]
            const inScope = t.prefix === "/" || path === t.prefix || path.startsWith(t.prefix + "/")
            if (directory && (inScope || t.prefix.startsWith(path + "/")) || path === "autoschematic.ron") {
                actions.push({
                    label: "List remote resources · " + t.prefix + " / " + t.connector,
                    run: () => guard(() => {
                            listTarget(i, directory && inScope ? (t.prefix === "/" ? path : path.slice(t.prefix.length + 1)) : "")
                        })
                })
            } else if (!directory && inScope) {
                actions.push({
                    label: "Compare with remote · " + t.connector,
                    run: () => guard(() => {
                            if (openFile(path))
                                compare(t.connector)
                        })
                })
            }
        }
        return actions
    }
    function showPicker(create) {
        guard(() => { if (create) setup.open(); else pick(false) })
    }
    Component.onCompleted: {
        Backend.windowReady()
        if (startupPath.length)
            openProject(startupPath, false)
    }
    onClosing: function (event) {
        if (unsaved) {
            event.accepted = false
            guard(() => {
                endEditing()
                win.close()
            })
        } else
            stop()
    }
    menuBar: MenuBar {
        enabled: !win.picking
        Menu {
            title: "&File"
            Action {
                text: "&New project…"
                shortcut: StandardKey.New
                onTriggered: win.showPicker(true)
            }
            Action {
                text: "&Open project…"
                shortcut: StandardKey.Open
                onTriggered: win.showPicker(false)
            }
            Menu {
                title: "Open &recent"
                enabled: win.recent.length > 0
                Repeater {
                    model: win.recent
                    MenuItem {
                        required property string modelData
                        text: modelData
                        onTriggered: win.guard(() => win.openProject(modelData, false))
                    }
                }
            }
            MenuSeparator {}
            Action {
                text: "&Save"
                shortcut: StandardKey.Save
                enabled: editor.canSave
                onTriggered: win.save()
            }
            Action {
                text: "Close project"
                enabled: !!win.project
                onTriggered: win.guard(() => win.closeProject())
            }
            MenuSeparator {}
            Action {
                text: "&Quit"
                shortcut: StandardKey.Quit
                onTriggered: win.close()
            }
        }
        Menu {
            title: "&View"
            Action {
                text: "Show explorer"
                shortcut: "Ctrl+B"
                enabled: !!win.project
                checkable: true
                checked: settings.showExplorer
                onTriggered: settings.showExplorer = !settings.showExplorer
            }
            Action {
                text: "Select terminal editor…"
                onTriggered: {
                    editorPicker.startEditing = false
                    editorPicker.open()
                }
            }
            Action {
                text: "Project terminal"
                shortcut: "Ctrl+Shift+T"
                enabled: !!win.project
                onTriggered: win.showTerminal()
            }
            MenuSeparator {}
            Action {
                text: "Project files"
                enabled: !!win.project
                onTriggered: win.guard(() => win.switchSource(false))
            }
            Action {
                text: "Remote resources"
                enabled: !!win.project
                onTriggered: win.guard(() => win.switchSource(true))
            }
            Action {
                text: "Refresh"
                shortcut: "F5"
                enabled: !!win.project
                onTriggered: win.guard(() => win.refresh())
            }
            MenuSeparator {}
            Action {
                text: "Show output"
                checkable: true
                checked: win.outputVisible
                enabled: !!win.project
                onTriggered: win.outputVisible = !win.outputVisible
            }
        }
        Menu {
            title: "&Autoschematic"
            implicitWidth: Math.min(win.width - 32, Math.max(270, ...win.targets.map(t => menuMeasure.advanceWidth("List resources · " + t.label) + 42)))
            enabled: !!win.project
            Repeater {
                model: win.targets
                MenuItem {
                    required property var modelData
                    required property int index
                    text: "List resources · " + modelData.prefix + " / " + modelData.connector
                    onTriggered: win.guard(() => win.listTarget(index))
                }
            }
            Menu {
                title: "New file from template…"
                enabled: win.targets.length > 0
                Repeater {
                    model: win.targets
                    MenuItem {
                        required property var modelData
                        text: modelData.label
                        onTriggered: win.guard(() => {
                            win.endEditing()
                            win.stop()
                            win.request("templates", modelData.prefix, modelData.connector, "")
                        })
                    }
                }
            }
            MenuSeparator {}
            Repeater {
                model: win.remoteTree ? [] : win.fileConnectors
                MenuItem {
                    required property string modelData
                    text: "Compare with remote · " + modelData
                    enabled: !win.editing
                    onTriggered: win.compare(modelData)
                }
            }
            Action {
                text: "Import selected file"
                enabled: win.remoteTree && !!win.fetched && !win.fetched.exists
                onTriggered: win.importFile()
            }
        }
    }
    FontMetrics { id: menuMeasure; font: win.font }
    ProjectSetup {
        id: setup
        catalogue: JSON.parse(Backend.starters())
        onAccepted: win.pick(true)
    }
    Templates {
        id: templatePicker
        onCreateFile: (address, content) => {
            const r = JSON.parse(Backend.createTemplate(prefix, address, content))
            if (r.error) { win.error(r.error); return }
            win.remoteTree = false
            explorer.refreshFiles()
            win.openFile(r.data)
            explorer.reveal(r.data)
            win.note = "Created " + r.data
        }
    }
    FolderDialog {
        id: picker
        title: win.creating ? "Choose an empty folder for the new project" : "Open Autoschematic project"
        onAccepted: win.openProject(Backend.folderPath(selectedFolder.toString()), win.creating)
    }
    Timer {
        interval: 75
        repeat: true
        running: win.picking
        onTriggered: {
            const s = Backend.pollPicker()
            if (!s)
                return
            win.picking = false
            const r = JSON.parse(s)
            if (r.error)
                win.error(r.error)
            else if (r.data)
                win.openProject(r.data, win.creating)
        }
    }
    Dialog {
        id: errorDialog
        title: "Batik"
        modal: true
        anchors.centerIn: parent
        width: Math.min(520, win.width - 64)
        standardButtons: Dialog.Ok
        contentItem: TextEdit {
            id: errorText
            color: Theme.ink
            font.family: Theme.sans
            font.pixelSize: 13
            wrapMode: TextEdit.Wrap
            textFormat: TextEdit.PlainText
            readOnly: true
            selectByMouse: true
        }
    }
    Dialog {
        id: editorPicker
        title: "Select terminal editor"
        modal: true
        anchors.centerIn: parent
        width: Math.min(480, win.width - 64)
        property bool startEditing: false
        property string validationError: ""
        function choose() {
            const command = editorCommand.editText.trim()
            const result = JSON.parse(Backend.validateEditor(command))
            if (result.error) {
                validationError = result.error
                return
            }
            settings.editorCommand = command
            close()
            if (startEditing)
                win.edit()
        }
        onOpened: {
            validationError = ""
            editorCommand.model = JSON.parse(Backend.editorChoices())
            editorCommand.editText = settings.editorCommand
            editorCommand.forceActiveFocus()
        }
        contentItem: ColumnLayout {
            ComboBox {
                id: editorCommand
                Layout.fillWidth: true
                editable: true
                Accessible.name: "Terminal editor command"
                onAccepted: editorPicker.choose()
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: "Enter an executable and any arguments. Save and exit in the editor to finish."
                color: Theme.secondary
            }
            Label {
                Layout.fillWidth: true
                visible: text.length > 0
                wrapMode: Text.Wrap
                text: editorPicker.validationError
                color: Theme.warning
            }
        }
        footer: DialogButtonBox {
            Button {
                text: "Select"
                DialogButtonBox.buttonRole: DialogButtonBox.ActionRole
                onClicked: editorPicker.choose()
            }
            standardButtons: Dialog.Cancel
            onRejected: editorPicker.reject()
        }
    }
    Dialog {
        id: discardDialog
        implicitWidth: Math.min(win.width - 64, 380)
        title: editor.canSave ? "Save changes before leaving?" : "Leave the terminal editor?"
        modal: true
        anchors.centerIn: parent
        standardButtons: (editor.canSave ? Dialog.Save : 0) | Dialog.Discard | Dialog.Cancel
        onAccepted: {
            win.afterSave = win.discardAction
            win.discardAction = null
            win.save()
        }
        onRejected: win.discardAction = null
        Label {
            text: win.filePath
            color: Theme.secondary
        }
        onDiscarded: {
            const action = win.discardAction
            win.discardAction = null
            if (action)
                action()
        }
    }
    Timer {
        interval: 60
        repeat: true
        running: win.operation !== ""
        onTriggered: win.receive()
    }

    Launcher {
        anchors.fill: parent
        recent: win.recent
        visible: !win.project
        enabled: !win.picking
        onPickRequested: create => win.showPicker(create)
        onRecentRequested: path => win.openProject(path, false)
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        visible: !!win.project
        enabled: !win.picking
        SplitView {
            orientation: Qt.Vertical
            Layout.fillWidth: true
            Layout.fillHeight: true
            SplitView {
                id: split
                SplitView.fillHeight: true
                SplitView.minimumHeight: 170
                handle: Rectangle {
                    implicitWidth: 1
                    color: SplitHandle.hovered || SplitHandle.pressed ? Theme.accent : Theme.line
                    containmentMask: Item {
                        x: -3
                        width: 7
                        height: split.height
                    }
                }
                Rectangle {
                    visible: settings.showExplorer
                    color: Theme.sidebar
                    SplitView.minimumWidth: 200
                    SplitView.preferredWidth: 270
                    SplitView.maximumWidth: win.width * 0.55
                    ColumnLayout {
                        anchors.fill: parent
                        spacing: 0
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.leftMargin: 16
                            Layout.rightMargin: 8
                            Layout.preferredHeight: 45
                            Text {
                                text: "Explorer"
                                font.family: Theme.sans
                                font.pixelSize: 14
                                font.weight: Font.DemiBold
                                color: Theme.ink
                                Layout.fillWidth: true
                            }
                            Tool {
                                glyph: "refresh"
                                hint: "Refresh (F5)"
                                onClicked: win.guard(() => win.refresh())
                            }
                        }
                        RowLayout {
                            Layout.leftMargin: 10
                            Layout.bottomMargin: 10
                            spacing: 3
                            Tool {
                                text: "Files"
                                active: !win.remoteTree
                                onClicked: {
                                    if (win.remoteTree)
                                        win.guard(() => win.switchSource(false))
                                }
                            }
                            Tool {
                                text: "Remote"
                                active: win.remoteTree
                                onClicked: {
                                    if (!win.remoteTree)
                                        win.guard(() => win.switchSource(true))
                                }
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true
                            height: 1
                            color: Theme.line
                        }
                        Text {
                            visible: !win.remoteTree
                            Layout.fillWidth: true
                            Layout.leftMargin: 15
                            Layout.topMargin: 13
                            Layout.bottomMargin: 7
                            text: win.project ? win.project.name : ""
                            font.family: Theme.mono
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                            color: Theme.secondary
                            elide: Text.ElideRight
                        }
                        ComboBox {
                            id: targetBox
                            visible: win.remoteTree && win.targets.length > 0
                            Layout.fillWidth: true
                            Layout.margins: 10
                            implicitHeight: 29
                            model: win.targets
                            textRole: "label"
                            currentIndex: win.targetIndex
                            Accessible.name: "Prefix and connector"
                            font.family: Theme.mono
                            font.pixelSize: 12
                            onActivated: function (index) {
                                win.guard(() => {
                                    win.rememberTarget(index)
                                    win.switchSource(true)
                                })
                            }
                        }
                        Label {
                            visible: win.remoteTree && !!win.listSnapshot
                            Layout.leftMargin: 14
                            Layout.bottomMargin: 5
                            text: win.listSnapshot ? win.listSnapshot.paths.length + " resources · " + Qt.formatTime(new Date(win.listSnapshot.time), "hh:mm:ss") : ""
                            color: Theme.muted
                            font.pixelSize: 11
                        }
                        Explorer {
                            id: explorer
                            actionsForRow: win.actionsForRow
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            remote: win.remoteTree
                            prefixes: win.project ? win.project.prefixes : ({})
                            selectedPath: win.remoteTree ? win.physicalPath : win.filePath
                            emptyMessage: win.remoteTree ? win.listMessage : ""
                            onChosen: path => win.guard(() => win.remoteTree ? win.fetchResource(path) : win.openFile(path))
                            onProblem: message => win.error(message)
                        }
                    }
                }
                Rectangle {
                    SplitView.fillWidth: true
                    SplitView.minimumWidth: 340
                    color: Theme.paper
                    ColumnLayout {
                        visible: win.filePath !== ""
                        anchors.fill: parent
                        spacing: 0
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.leftMargin: 19
                            Layout.rightMargin: 14
                            Layout.preferredHeight: 42
                            spacing: 8
                            Glyph {
                                shape: "file"
                                ink: Theme.muted
                                Layout.preferredWidth: 14
                                Layout.preferredHeight: 14
                            }
                            Text {
                                Layout.fillWidth: true
                                text: win.filePath
                                elide: Text.ElideMiddle
                                font.family: Theme.mono
                                font.pixelSize: 12
                                color: Theme.secondary
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true
                            height: 1
                            color: Theme.line
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.leftMargin: 17
                            Layout.rightMargin: 12
                            Layout.preferredHeight: 43
                            spacing: 5
                            Text {
                                text: editor.active ? editor.editorName + (editor.dirty ? " · edited" : "") : win.mode
                                font.family: Theme.sans
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                                color: Theme.accent
                            }
                            Text {
                                Layout.fillWidth: true
                                visible: !!win.fetched && win.mode !== "Local"
                                text: win.fetched ? win.fetched.prefix + " / " + win.fetched.connector + "  ·  " + Qt.formatTime(new Date(win.fetched.time), "hh:mm:ss") : ""
                                elide: Text.ElideMiddle
                                color: Theme.muted; font.pixelSize: 11
                            }
                            Item { visible: !win.fetched || win.mode === "Local"; Layout.fillWidth: true }
                            Tool {
                                visible: !win.editing && !win.remoteTree && win.fileConnectors.length > 0
                                text: "Compare…"
                                onClicked: {
                                    if (win.fileConnectors.length === 1)
                                        win.compare(win.fileConnectors[0])
                                    else
                                        compareMenu.popup()
                                }
                                Menu {
                                    id: compareMenu
                                    Repeater {
                                        model: win.fileConnectors
                                        MenuItem {
                                            required property string modelData
                                            text: modelData
                                            onTriggered: win.compare(modelData)
                                        }
                                    }
                                }
                            }
                            Tool {
                                visible: !win.editing && !!win.fetched && !win.fetched.missing && win.mode !== "Remote"
                                text: "Remote"
                                onClicked: win.mode = "Remote"
                            }
                            Tool {
                                visible: !win.editing && !!win.fetched && win.fetched.exists && win.mode !== "Diff"
                                text: "Diff"
                                onClicked: win.mode = "Diff"
                            }
                            Tool {
                                visible: !win.editing && win.mode !== "Local" && !!win.fetched && win.fetched.exists
                                text: "Local"
                                onClicked: {
                                    const r = JSON.parse(Backend.readFile(win.filePath))
                                    if (r.error)
                                        win.error(r.error)
                                    else {
                                        win.localText = r.data
                                        win.mode = "Local"
                                    }
                                }
                            }
                            Tool {
                                visible: !win.editing && (win.mode === "Local" || win.mode === "Diff")
                                text: win.mode === "Diff" ? "Edit local" : "Edit"
                                framed: true
                                onClicked: {
                                    win.edit()
                                }
                            }
                            Tool {
                                visible: win.editing
                                text: "Done"
                                onClicked: win.guard(() => win.finishEdit())
                            }
                            Tool {
                                visible: editor.canSave
                                text: "Save"
                                primary: true
                                onClicked: win.save()
                            }
                            Tool {
                                visible: win.mode === "Remote" && !!win.fetched && !win.fetched.exists
                                text: "Import file"
                                framed: true
                                onClicked: win.importFile()
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true
                            height: 1
                            color: Theme.line
                        }
                        Item {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            Document {
                                id: document
                                anchors.fill: parent
                                source: win.sourceText
                                syntax: win.ext
                                visible: win.mode !== "Diff" && !editor.active
                            }
                            Comparison {
                                anchors.fill: parent
                                visible: win.mode === "Diff"
                                snapshot: visible ? win.fetched : null
                            }
                            TerminalEditor {
                                id: editor
                                anchors.fill: parent
                                onProblem: message => { win.afterSave = null; win.error(message) }
                                onSaved: content => {
                                    win.localText = content
                                    win.fetched = null
                                    win.note = "Saved"
                                    if (win.filePath === "autoschematic.ron") {
                                        const r = JSON.parse(Backend.openProject(win.project.root))
                                        if (!r.error) {
                                            win.project = r.data
                                            win.updateTargets(r.data)
                                            win.listings = Object.create(null)
                                        }
                                    }
                                    if (win.afterSave) win.runAfterSave()
                                }
                                onFinished: win.finishEdit()
                            }
                        }
                    }
                    Text {
                        visible: win.filePath === ""
                        anchors.centerIn: parent
                        text: win.operation === "get" ? "Fetching resource…" : win.remoteTree ? "Select a remote resource." : "Select a file to inspect."
                        color: Theme.muted
                        font.family: Theme.sans
                        font.pixelSize: 13
                    }
                }
            }
            OutputPane {
                id: output
                visible: win.outputVisible
                SplitView.preferredHeight: 160
                SplitView.minimumHeight: 78
                onDismissed: win.outputVisible = false
                onProblem: message => win.error(message)
            }
        }
        Rectangle {
            Layout.fillWidth: true
            height: 1
            color: Theme.line
        }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 28
            color: Theme.bar
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 16
                spacing: 7
                Glyph {
                    visible: branch.text !== ""
                    shape: "branch"
                    Layout.preferredWidth: 13
                    Layout.preferredHeight: 13
                }
                Text {
                    id: branch
                    text: win.project ? win.project.branch : ""
                    font.family: Theme.mono
                    font.pixelSize: 11
                    color: Theme.secondary
                }
                Text {
                    Layout.fillWidth: true
                    Layout.leftMargin: 12
                    elide: Text.ElideMiddle
                    text: win.operation ? (win.operation === "list" ? "Listing resources…" : win.operation === "templates" ? "Loading templates…" : "Fetching remote…") : win.note
                    font.family: Theme.sans
                    font.pixelSize: 11
                    color: Theme.muted
                }
                Tool {
                    text: win.outputVisible ? "Hide output" : "Show output"
                    implicitHeight: 24
                    onClicked: win.outputVisible = !win.outputVisible
                }
                Tool {
                    visible: !!win.operation
                    text: "Cancel"
                    implicitHeight: 22
                    onClicked: {
                        win.stop()
                        win.listMessage = "Request cancelled."
                    }
                }
                Text {
                    text: win.filePath ? (win.mode === "Diff" ? "DIFF" : win.ext.toUpperCase()) : ""
                    font.family: Theme.mono
                    font.pixelSize: 10
                    color: Theme.muted
                }
                Text {
                    visible: win.filePath !== "" && !editor.active && win.mode !== "Diff"
                    Layout.leftMargin: 10
                    text: document.lineCount + (document.lineCount === 1 ? " line" : " lines")
                    font.family: Theme.mono
                    font.pixelSize: 10
                    color: Theme.muted
                }
            }
        }
    }
}
