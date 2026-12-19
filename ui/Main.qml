import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtCore
import batik

ApplicationWindow {
    id: win
    required property string startupPath
    width: 1280
    height: 734
    minimumWidth: 760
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
        property bool showExplorer: true
        property bool showAgent: true
        property string theme: "Batik Dark"
    }
    readonly property var recent: JSON.parse(settings.history)
    property var project: null
    property string panel: "Files"
    property bool picking: false
    property bool creating: false
    property bool outputVisible: false
    property string note: ""
    property string configStamp: ""
    property int diagnosticRevision: 0
    property bool configDirty: false
    property var targets: []
    property int targetIndex: 0
    readonly property var target: targets[targetIndex] || null
    property var listings: new Map()
    property string listMessage: ""
    property var kinds: ({})
    property var installations: ({})
    property var processes: ({})
    property var callbacks: new Map()
    property int inspecting: 0
    property int listing: 0
    property int scanJob: 0
    property int installJob: 0
    property int statusJob: 0
    property int classifyJob: 0
    property var classifyPaths: []
    property int selected: -1
    property var snapshots: new Map()
    readonly property var activeTab: selected >= 0 && selected < tabs.count ? tabs.get(selected) : null
    readonly property string view: activeTab?.view || ""
    readonly property string filePath: activeTab?.path || ""
    property var snapshot: null
    property string fallbackText: ""
    readonly property var activities: [
        {name: "Files", glyph: "files"}, {name: "Remote resources", glyph: "cloud"},
        {name: "Resource map", glyph: "map"}, {name: "Running connectors", glyph: "pulse"},
        {name: "Prefix builder", glyph: "builder"}]
    ListModel { id: tabs }

    function error(message) {
        errorText.text = message
        errorDialog.open()
    }
    function report(message) {
        output.appendError(message)
        output.current = "Errors"
        outputVisible = true
        note = message.split("\n")[0]
    }
    function canLeaveProject() {
        const r = JSON.parse(Backend.checkEditor())
        if (r.error) report(r.error)
        return !r.error
    }
    function saveConfig() {
        const r = JSON.parse(Backend.saveViewer())
        if (r.error) report(r.error)
        else if (Backend.configStamp() !== configStamp) reloadProject()
    }
    onClosing: close => { close.accepted = canLeaveProject() }
    function showOutput(heading = "") {
        output.current = "Output"
        outputVisible = true
        if (heading) output.append("› " + heading + "\n", true)
    }
    function request(payload, completed) {
        const heading = {
            list: () => "List remote resources · " + payload.prefix + " / " + payload.connector,
            get: () => "Read remote resource · " + payload.address,
            rescan: () => "Rescan infrastructure · " + payload.address,
            scan: () => (payload.overwrite ? "Import with overwrite · " : "Import missing resources · ") + (payload.address || "."),
            install: () => "autoschematic install"
        }[payload.operation]
        if (heading) showOutput(heading())
        const r = JSON.parse(Backend.request(JSON.stringify(payload)))
        if (r.error) { report(r.error); return 0 }
        callbacks.set(r.data, completed)
        return r.data
    }
    function cancel(id) {
        if (id) { callbacks.delete(id); Backend.cancel(id) }
    }
    function poll() {
        const packet = Backend.poll()
        if (!packet) return
        const batch = JSON.parse(packet)
        if (batch.agent) {
            if (batch.agent.state) agentPane.showConversation(batch.agent.state)
            else if (batch.agent.delta) agentPane.appendDelta(batch.agent.stream_chat,batch.agent.delta)
            if (batch.agent.browser && !Qt.openUrlExternally(batch.agent.browser)) agentPane.problem = "Could not open your browser for sign-in."
            if (batch.agent.show_output) showOutput()
            output.append(batch.agent.log, batch.agent.show_output)
            if (batch.agent.change) refreshAgentChanges(batch.agent.change)
        }
        output.append(batch.output)
        for (const event of batch.events) {
            if (event.stopped) {
                const pending = Array.from(callbacks.values())
                callbacks.clear()
                kinds = ({})
                for (const done of pending) done({error:event.stopped})
                report(event.stopped)
                continue
            }
            const done = callbacks.get(event.id)
            callbacks.delete(event.id)
            if (done) done(event)
        }
    }
    function agentAction(payload) {
        const reply = JSON.parse(Backend.agentAction(JSON.stringify(payload)))
        agentPane.actionFeedback(payload.action,reply.error || reply.data?.storage_error || "")
        if (!reply.data) return
        agentPane.showConversation(reply.data)
        if (payload.action === "send") agentPane.sent()
    }
    function refreshAgentChanges(change) {
        if (change === "config") { reloadProject(); return }
        if (change === "installations") {
            if (view === "Connectors") checkInstallations()
            return
        }
        explorer.refreshFiles()
        for (let i = 0; i < tabs.count; ++i) {
            const tab = tabs.get(i)
            if (tab.view === "Local" && !tab.editable) refreshLocal(tab.path)
        }
        if (view === "Map") mapView.refresh()
        if (panel === "Remote resources") listRemote(true)
    }
    function classify(paths) {
        if (project?.configError) return
        classifyPaths = paths.filter(p => !Object.prototype.hasOwnProperty.call(kinds,p))
        if (!classifyJob && classifyPaths.length) classifyTimer.restart()
    }
    function classifyNext() {
        if (!project || !classifyPaths.length || classifyJob) return
        const batch = classifyPaths.splice(0,32)
        classifyJob = request({operation:"classify",paths:batch}, r => {
            classifyJob = 0
            if (r.data) kinds = Object.assign({},kinds,r.data)
            if (r.error) output.appendError(r.error)
            if (classifyPaths.length) classifyTimer.restart()
        })
    }
    Timer { id: classifyTimer; interval: 40; onTriggered: win.classifyNext() }
    Timer { running: !!win.project; interval: 75; repeat: true; onTriggered: win.poll() }
    Timer { running: !!win.project; interval: 250; repeat: true; onTriggered: win.pollEditor() }
    function pollEditor() {
        const state = Backend.editorState(diagnosticRevision)
        if (!state) return
        const r = JSON.parse(state)
        if (r.exitedSession) { editorExited(r.exitedSession); return }
        if (!r.data) return
        configDirty = r.data.dirty
        diagnosticRevision = r.data.revision
        if (r.data.diagnostics) output.setDiagnostics(r.data.diagnostics)
        if (view === "Local" && activeTab?.session && r.data.active_path && filePath !== r.data.active_path) {
            const tab = findTab(tabKey("Local",r.data.active_path))
            if (tab >= 0) activate(tab,true)
        }
    }
    function getStatus() {
        if (!statusJob && project && !project.configError) statusJob = request({operation:"top"}, r => {
            statusJob = 0
            if (r.data) {
                processes = r.data
                if (Object.values(processes).some(group => Object.values(group).includes("Dead"))) kinds = ({})
            }
            else if (r.error) report(r.error)
        })
    }
    Timer { running: !!win.project && win.panel === "Running connectors" && settings.showExplorer; interval: 1500; repeat: true; onTriggered: win.getStatus() }
    function checkInstallations() {
        if (!project || project.configError) return
        request({operation:"installations"}, r => { if (r.data) installations = r.data; else report(r.error) })
    }
    function install() {
        if (installJob) return
        installJob = request({operation:"install"}, r => {
            installJob = 0
            if (r.error) report(r.error)
            else note = "Connector installation complete"
            reloadProject()
        })
    }
    function pick(create) {
        creating = create
        const result = JSON.parse(Backend.pickFolder(picker.title, project?.root || recent[0] || ""))
        if (result.error) error(result.error)
        else if (result.data) picking = true
        else picker.open()
    }
    function clearWorkspace(closeBackend = true) {
        classifyTimer.stop()
        selected = -1
        Backend.resetEditor()
        diagnosticRevision = 0
        configDirty = false
        tabs.clear()
        mapView.reset()
        mapNav.reset()
        snapshots = new Map()
        snapshot = null
        callbacks.clear()
        classifyPaths = []
        inspecting = listing = scanJob = installJob = statusJob = classifyJob = 0
        listings = new Map()
        kinds = ({}); installations = ({}); processes = ({})
        output.reset()
        agentPane.reset()
        outputVisible = false
        note = ""
        project = null
        if (closeBackend) Backend.closeProject()
    }
    function applyConfig(data) {
        const stamp = Backend.configStamp()
        const changed = project?.root === data.root && configStamp !== stamp
        project = data
        configStamp = stamp
        if (changed) {
            refreshLocal("autoschematic.ron")
            const r = JSON.parse(Backend.reloadEditorConfig())
            if (r.error) report(r.error)
        }
        if (data.configError && data.configError !== output.configError) {
            output.current = "Errors"
            outputVisible = true
        }
        output.setConfigError(data.configError || "")
        if (data.configError) {
            callbacks.clear()
            inspecting = listing = scanJob = installJob = statusJob = classifyJob = 0
            processes = ({}); installations = ({})
            classifyPaths = []
            explorer.setAddresses([])
        }
        if (!data.configError) request({operation:"sync"}, r => {if (r.error) report(r.error)})
        const saved = JSON.parse(settings.scopes)[data.root]
        const choices = []
        for (const [prefix,names] of Object.entries(data.prefixes))
            for (const connector of names) choices.push({prefix, connector, label: prefix + "   /   " + connector})
        targets = choices
        targetIndex = Math.max(0,choices.findIndex(t => JSON.stringify([t.prefix,t.connector]) === saved))
        listings = new Map()
        cancel(classifyJob); classifyJob = 0
        cancel(listing); listing = 0
        kinds = ({})
        if (view === "Connectors") checkInstallations()
    }
    function openProject(path, create) {
        if (!canLeaveProject()) return
        const r = JSON.parse(create ? Backend.createProject(path,setup.prefix,JSON.stringify(setup.selection)) : Backend.openProject(path))
        if (r.error) { error(r.error); return }
        for (const id of callbacks.keys()) Backend.cancel(id)
        clearWorkspace(false)
        panel = "Files"
        applyConfig(r.data)
        const chat = JSON.parse(Backend.agentOpen(StandardPaths.writableLocation(StandardPaths.AppLocalDataLocation).toString()))
        if (chat.data) agentPane.showConversation(chat.data)
        else agentPane.problem = chat.error
        settings.history = JSON.stringify([project.root,...recent.filter(p => p !== project.root)].slice(0,10))
        settings.sync()
        explorer.localExpanded = new Set()
        explorer.resetTree()
        openFile("autoschematic.ron")
    }
    Timer {
        running: !!win.project; repeat: true; interval: 1200
        onTriggered: {
            if (Backend.configStamp() !== win.configStamp) win.reloadProject()
        }
    }
    function reloadProject() {
        const r = JSON.parse(Backend.openProject(project.root))
        if (r.error) { error(r.error); return }
        applyConfig(r.data)
        explorer.refreshFiles()
        if (project.configError) {
            if (findTab(tabKey("Local","autoschematic.ron")) < 0) openFile("autoschematic.ron")
            return
        }
        if (panel === "Running connectors") getStatus()
        if (panel === "Remote resources") listRemote(true)
    }
    function configure(action,prefix,name) {
        const r = JSON.parse(Backend.configure(action,prefix,name))
        if (r.error) { error(r.error); return }
        applyConfig(r.data)
        explorer.refreshFiles()
        note = "Updated autoschematic.ron"
    }
    function choosePanel(name) {
        settings.showExplorer = true
        panel = name
        if (name === "Resource map") { openMap(); return }
        if (name === "Running connectors") getStatus()
        if (name === "Files" || name === "Remote resources") {
            explorer.resetTree()
            if (name === "Remote resources") listRemote(false)
        }
    }
    function tabKey(view,path,prefix = "",connector = "") {
        return JSON.stringify([view,path,prefix,connector])
    }
    function findTab(key) {
        for (let i=0; i<tabs.count; ++i) if (tabs.get(i).key === key) return i
        return -1
    }
    function activate(i, editorReady = false) {
        if (i < 0 || i >= tabs.count) {selected = -1; snapshot = null; return}
        const t = tabs.get(i)
        if (!editorReady && t.view === "Local" && t.session) {
            const r = JSON.parse(Backend.openViewer(t.path,0))
            if (r.error) { report(r.error); return }
        }
        selected = i
        snapshot = snapshots.get(t.key) || null
        fallbackText = snapshot?.fallback || ""
        document.clearLocation()
        if (t.view === "Local" && t.session) Qt.callLater(() => surface.focusTerminal())
    }
    function addTab(view,path,session,data,prefix = "",connector = "",editable = false) {
        const key = tabKey(view,path,prefix,connector)
        let i = findTab(key)
        if (data) snapshots.set(key,data)
        if (i < 0) {
            i = tabs.count
            tabs.append({key,view,path,session,pinned:false,editable})
        } else if (view === "Local") {
            tabs.setProperty(i,"session",session)
            tabs.setProperty(i,"editable",editable)
        }
        activate(i,true)
    }
    function closeTab(i) {
        if (i < 0 || i >= tabs.count) return
        const t = tabs.get(i)
        if (t.session) {
            const r = JSON.parse(Backend.closeViewer(t.path))
            if (r.error) { report(r.error); return }
        }
        const next = i < selected ? selected-1 : i === selected ? Math.min(i,tabs.count-2) : selected
        snapshots.delete(t.key)
        tabs.remove(i)
        activate(next)
    }
    function pinTab(i) {
        const key = activeTab?.key
        const pinned = !tabs.get(i).pinned
        tabs.setProperty(i,"pinned",pinned)
        let firstRegular = 0
        for (let j=0; j<tabs.count; ++j) if (j !== i && tabs.get(j).pinned) firstRegular++
        if (firstRegular !== i) tabs.move(i,firstRegular,1)
        if (key) activate(findTab(key))
    }
    function openFile(path,line = 0) {
        cancel(inspecting); inspecting = 0
        const key = tabKey("Local",path)
        const i = findTab(key)
        if (i >= 0 && !line) { activate(i); return }
        const r = JSON.parse(Backend.openViewer(path,line))
        let data = null
        if (r.error) {
            const read = JSON.parse(Backend.readFile(path))
            if (i >= 0 && tabs.get(i).session) { report(r.error); return }
            if (read.error) {
                if (path === "autoschematic.ron") report(read.error)
                else error(read.error)
                return
            }
            data = {fallback:read.data}
            note = r.error
        }
        addTab("Local",path,r.data?.session || 0,data,"","",r.data?.editable || false)
        if (line && !r.data) document.goToLine(line)
    }
    function refreshLocal(path) {
        const i = findTab(tabKey("Local",path))
        if (i < 0) return
        if (tabs.get(i).session) {
            const r = JSON.parse(Backend.refreshViewer(path))
            if (r.error) report(r.error)
        } else {
            const r = JSON.parse(Backend.readFile(path))
            if (r.error) { report(r.error); return }
            snapshots.set(tabs.get(i).key,{fallback:r.data})
            if (i === selected) fallbackText = r.data
        }
    }
    function editorExited(id) {
        Backend.resetEditor()
        diagnosticRevision = 0
        configDirty = false
        output.setDiagnostics([])
        for (let i = 0; i < tabs.count; ++i) {
            const t = tabs.get(i)
            if (t.session !== id) continue
            const r = JSON.parse(Backend.readFile(t.path))
            snapshots.set(t.key,{fallback:r.data || ""})
            if (i === selected) fallbackText = r.data || ""
            tabs.setProperty(i,"session",0)
            tabs.setProperty(i,"editable",false)
        }
        note = "Neovim exited · read-only preview"
    }
    function manageConnectors(prefix = "") {
        addTab("Connectors","",0,null)
        if (prefix) connectors.prefix = prefix
        checkInstallations()
    }
    function openMap() {
        cancel(inspecting); inspecting = 0
        const path = view === "Local" && filePath !== "autoschematic.ron" ? filePath : ""
        addTab("Map","",0,null)
        mapView.enter(path)
    }
    function scopeKey() {return JSON.stringify([target.prefix,target.connector])}
    function listRemote(force) {
        if (project?.configError) { listMessage = "Fix autoschematic.ron to list resources"; return }
        cancel(listing); listing = 0
        explorer.setAddresses([])
        if (!target) {listMessage = "No configured connectors"; return}
        const key = scopeKey()
        if (listings.has(key) && !force) {
            explorer.setAddresses(listings.get(key))
            listMessage = "No remote resources"
            return
        }
        listMessage = "Listing resources…"
        listing = request({operation:"list",prefix:target.prefix,connector:target.connector},r => {
            listing = 0
            if (r.error) {listMessage = "Could not list resources"; report(r.error); return}
            listings.set(key,r.data.paths)
            if (panel === "Remote resources" && target && scopeKey() === key) {
                explorer.setAddresses(r.data.paths)
                listMessage = "No remote resources"
            }
        })
    }
    function inspect(payload, importing = false) {
        cancel(inspecting)
        note = payload.operation === "rescan" ? "Rescanning " + payload.address : "Fetching " + payload.address
        inspecting = request(payload,r => {
            inspecting = 0
            if (r.error) {report(r.error); return}
            note = ""
            const data = r.data
            if (importing) {importFile(data); return}
            showSnapshot(payload.operation === "rescan" && data.exists ? "Diff" : "Remote",data)
        })
    }
    function showSnapshot(view,data) {
        addTab(view,data.path,0,data,data.prefix,data.connector)
    }
    function importFile(data) {
        showOutput("Import " + data.path)
        const r = JSON.parse(Backend.importFile(data.prefix,data.connector,data.physical,data.path,data.content,JSON.stringify(data.outputs)))
        if (r.error) {report(r.error); return}
        output.append("Imported " + data.path + "\n")
        choosePanel("Files")
        explorer.refreshFiles()
        explorer.reveal(data.path)
        openFile(data.path)
    }
    function scanFolder(path) {
        if (scanJob) return
        scanDialog.folder = path
        overwriteScan.checked = false
        scanDialog.open()
    }
    function importFolder(path, overwrite) {
        if (scanJob) return
        note = "Scanning infrastructure…"
        scanJob = request({operation:"scan",address:path,overwrite:overwrite}, r => {
            scanJob = 0
            explorer.refreshFiles()
            for (let i = 0; i < tabs.count; ++i) {
                const t = tabs.get(i)
                if (t.view === "Local" && (!path || t.path.startsWith(path + "/"))) refreshLocal(t.path)
            }
            if (view === "Map") mapView.refresh()
            if (r.error) report(r.error)
            else {note = "Imported " + r.data.count + " resources"; output.append(note + "\n")}
        })
    }
    function actionsForRow(path,directory) {
        if (panel === "Remote resources") {
            if (directory) return [{label:"Refresh remote list",run:() => listRemote(true)}]
            const payload = {operation:"get",prefix:target.prefix,connector:target.connector,address:path}
            return [{label:"Open remote snapshot",run:() => inspect(payload)},
                    {label:"Import file into project",run:() => inspect(payload,true)}]
        }
        const scoped = Object.keys(project.prefixes).some(p => p === "/" || path === p || path.startsWith(p+"/") || directory && p.startsWith(path+"/"))
        if (directory) return scoped ? [{label:"Scan Infra from Here",run:() => scanFolder(path)}] : []
        const actions = [{label:"Open file",run:() => openFile(path)}]
        if (scoped && path !== "autoschematic.ron" && (!kinds[path] || kinds[path] === "Resource")) {
            actions.push({label:"Rescan Infra",run:() => inspect({operation:"rescan",address:path})})
            actions.push({label:"Review plan…",run:() => {
                settings.showAgent = true
                agentPane.reviewPaths([path])
            }})
        }
        return actions
    }
    function refresh() {
        if (!project) return
        reloadProject()
        if (view === "Map") mapView.refresh()
        else if (view === "Local") refreshLocal(filePath)
        else if (snapshot && view === "Diff") inspect({operation:"rescan",address:filePath})
        else if (snapshot && view === "Remote") inspect({operation:"get",prefix:snapshot.prefix,connector:snapshot.connector,address:snapshot.physical})
    }

    function applyTheme() {
        Theme.name = settings.theme
        const r = JSON.parse(Backend.setTheme(JSON.stringify(Theme.terminalPalette),JSON.stringify(Theme.editorPalette)))
        if (r.error) report(r.error)
    }
    Connections { target: settings; function onThemeChanged() { win.applyTheme() } }
    Component.onCompleted: {
        Backend.windowReady()
        applyTheme()
        if (startupPath) openProject(startupPath,false)
    }
    menuBar: MenuBar {
        enabled: !win.picking
        WorkbenchMenu {
            title: "&File"
            Action { text: "New project…"; shortcut: StandardKey.New; onTriggered: setup.open() }
            Action { text: "Open project…"; shortcut: StandardKey.Open; onTriggered: win.pick(false) }
            WorkbenchMenu {
                title: "Open recent"; enabled: win.recent.length > 0
                Repeater {
                    model: win.recent
                    MenuItem {
                        required property string modelData
                        text: modelData; leftPadding: 14; rightPadding: 14; topPadding: 7; bottomPadding: 7
                        onTriggered: win.openProject(modelData,false)
                    }
                }
            }
            MenuSeparator {}
            Action { text: "Save configuration"; shortcut: StandardKey.Save; enabled: !!win.activeTab?.editable; onTriggered: win.saveConfig() }
            Action { text: "Close project"; enabled: !!win.project; onTriggered: { if (win.canLeaveProject()) win.clearWorkspace() } }
            Action { text: "Quit"; shortcut: StandardKey.Quit; onTriggered: win.close() }
        }
        WorkbenchMenu {
            title: "&View"; enabled: !!win.project
            Action { text: "Explorer"; shortcut: "Ctrl+B"; checkable: true; checked: settings.showExplorer; onTriggered: settings.showExplorer = !settings.showExplorer }
            Action { text: "Agent sidebar"; checkable: true; checked: settings.showAgent; onTriggered: settings.showAgent = !settings.showAgent }
            Action { text: "Resource map"; shortcut: "Ctrl+Shift+M"; onTriggered: win.choosePanel("Resource map") }
            Action { text: "Manage Connectors"; onTriggered: win.manageConnectors() }
            Action { text: "Errors"; onTriggered: {win.outputVisible = true; output.current = "Errors"} }
            Action { text: "Project terminal"; shortcut: "Ctrl+Shift+T"; onTriggered: {win.outputVisible = true; output.showTerminal()} }
            Action { text: "Refresh"; shortcut: "F5"; onTriggered: win.refresh() }
        }
        WorkbenchMenu {
            title: "&Theme"
            Repeater {
                model: Theme.names
                MenuItem {
                    required property string modelData
                    text: modelData; checkable: true; checked: settings.theme === modelData
                    onTriggered: {settings.theme = modelData; settings.sync()}
                }
            }
        }
    }
    Shortcut { sequences: [StandardKey.Close]; enabled: !!win.activeTab && !win.activeTab.pinned; onActivated: win.closeTab(win.selected) }
    Shortcut { sequence: "Ctrl+Tab"; enabled: tabs.count > 1; onActivated: win.activate((win.selected+1)%tabs.count) }
    Shortcut { sequences: [StandardKey.Find]; enabled: document.visible; onActivated: document.findInFile() }
    ProjectSetup { id: setup; catalogue: JSON.parse(Backend.starters()); onAccepted: win.pick(true) }
    FolderDialog { id: picker; title: win.creating ? "Choose an empty folder for the new project" : "Open Autoschematic project"; onAccepted: win.openProject(Backend.folderPath(selectedFolder.toString()),win.creating) }
    Timer {
        running: win.picking; interval: 75; repeat: true
        onTriggered: {
            const reply = Backend.pollPicker()
            if (!reply) return
            win.picking = false
            const r = JSON.parse(reply)
            if (r.error) win.error(r.error)
            else if (r.data) win.openProject(r.data,win.creating)
        }
    }
    Dialog {
        id: scanDialog
        property string folder: ""
        title: "Import remote resources?"
        modal: true
        anchors.centerIn: parent
        width: Math.min(460, win.width - 64)
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: standardButton(Dialog.Ok).text = "Import"
        onAccepted: win.importFolder(folder, overwriteScan.checked)
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                text: "Scan " + (scanDialog.folder || "the entire project") + " and write definitions and outputs to the working tree."
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }
            CheckBox { id: overwriteScan; text: "Overwrite existing definitions" }
            Label {
                Layout.fillWidth: true
                text: overwriteScan.checked ? "Local edits to matching resources will be replaced." : "Existing definitions will be skipped."
                color: overwriteScan.checked ? Theme.warning : Theme.secondary
                wrapMode: Text.Wrap
            }
        }
    }
    Dialog {
        id: errorDialog; title: "Batik"; modal: true; anchors.centerIn: parent
        width: Math.min(520,win.width-64); standardButtons: Dialog.Ok
        contentItem: TextEdit { id: errorText; color: Theme.ink; wrapMode: TextEdit.Wrap; textFormat: TextEdit.PlainText; readOnly: true; selectByMouse: true }
    }
    Launcher { anchors.fill: parent; recent: win.recent; visible: !win.project; enabled: !win.picking; onPickRequested: create => {if (create) setup.open(); else win.pick(false)}; onRecentRequested: path => win.openProject(path,false) }

    ColumnLayout {
        anchors.fill: parent; spacing: 0; visible: !!win.project; enabled: !win.picking
        RowLayout {
            Layout.fillWidth: true; Layout.fillHeight: true; spacing: 0
            Rectangle {
                Layout.preferredWidth: 48; Layout.fillHeight: true; color: Theme.paper
                ColumnLayout {
                    anchors.fill: parent; spacing: 0
                    Repeater {
                        model: win.activities
                        ActivityButton {
                            required property var modelData
                            text: modelData.name; glyph: modelData.glyph
                            selected: settings.showExplorer && win.panel === text
                            onClicked: win.choosePanel(text)
                        }
                    }
                    Item { Layout.fillHeight: true }
                    ActivityButton { text: "Preferences"; glyph: "gear"; selected: settings.showExplorer && win.panel === text; onClicked: win.choosePanel(text) }
                }
            }
            SplitView {
                id: split
                Layout.fillWidth: true; Layout.fillHeight: true
                handle: ResizeHandle {}
                Rectangle {
                    visible: settings.showExplorer; color: Theme.sidebar
                    SplitView.preferredWidth: win.width < 900 ? 200 : 252
                    SplitView.minimumWidth: 160; SplitView.maximumWidth: Math.max(200,win.width * 0.42)
                    ColumnLayout {
                        anchors.fill: parent; spacing: 0
                        RowLayout {
                            Layout.fillWidth: true; Layout.preferredHeight: 38; Layout.leftMargin: 14; Layout.rightMargin: 7
                            Label { Layout.fillWidth: true; text: win.panel; font.weight: Font.DemiBold; color: Theme.ink }
                            Tool { visible: win.panel !== "Preferences"; glyph: "refresh"; hint: "Refresh"; onClicked: win.refresh() }
                        }
                        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
                        Tool {
                            visible: win.panel === "Files"; Layout.leftMargin: 4; Layout.topMargin: 5
                            text: win.project?.name || ""; glyph: win.project?.prefixes["/"] ? "prefix" : "folder"
                            hint: "Project folder actions"; onClicked: rootMenu.popup()
                            WorkbenchMenu { id: rootMenu; Action { text: "Scan Infra from Here"; enabled: win.targets.length > 0 && !win.scanJob; onTriggered: win.scanFolder("") } }
                            TapHandler { acceptedButtons: Qt.RightButton; onTapped: rootMenu.popup() }
                        }
                        WorkbenchCombo {
                            visible: win.panel === "Remote resources" && win.targets.length > 0
                            Layout.fillWidth: true; Layout.margins: 10
                            model: win.targets; textRole: "label"; currentIndex: win.targetIndex
                            Accessible.name: "Prefix and connector"
                            onActivated: i => {
                                win.targetIndex = i
                                const saved = JSON.parse(settings.scopes)
                                saved[win.project.root] = win.scopeKey()
                                settings.scopes = JSON.stringify(saved)
                                win.listRemote(false)
                            }
                        }
                        Explorer {
                            id: explorer; visible: win.panel === "Files" || win.panel === "Remote resources"
                            Layout.fillWidth: true; Layout.fillHeight: true
                            remote: win.panel === "Remote resources"; prefixes: win.project?.prefixes || ({})
                            selectedPath: remote ? win.snapshot?.physical || "" : win.filePath; filesystem: Backend
                            kinds: win.kinds; actionsForRow: win.actionsForRow
                            emptyMessage: remote ? win.listMessage : ""
                            onFilesShown: paths => win.classify(paths)
                            onChosen: path => remote ? win.inspect({operation:"get",prefix:win.target.prefix,connector:win.target.connector,address:path}) : win.openFile(path)
                            onProblem: message => win.error(message)
                        }
                        MapNavigator {
                            id: mapNav; visible: win.panel === "Resource map"; Layout.fillWidth: true; Layout.fillHeight: true
                            snapshot: mapView.snapshot; selectedId: mapView.selectedId
                            onChosen: i => {win.addTab("Map","",0,null); mapView.choose(i)}
                        }
                        RunningConnectors { visible: win.panel === "Running connectors"; Layout.fillWidth: true; Layout.fillHeight: true; processes: win.processes }
                        PrefixBuilder {
                            visible: win.panel === "Prefix builder"; Layout.fillWidth: true; Layout.fillHeight: true
                            prefixes: win.project?.prefixes || ({})
                            enabled: !win.project?.configError && !win.installJob
                            onChange: (action,prefix,name) => win.configure(action,prefix,name)
                            onManage: prefix => win.manageConnectors(prefix)
                        }
                        ColumnLayout {
                            visible: win.panel === "Preferences"; Layout.fillWidth: true; Layout.fillHeight: true; Layout.margins: 12
                            Label { text: "Color theme"; color: Theme.ink }
                            WorkbenchCombo {
                                Layout.fillWidth: true; model: Theme.names; currentIndex: Theme.names.indexOf(settings.theme)
                                Accessible.name: "Color theme"
                                onActivated: i => {settings.theme = Theme.names[i]; settings.sync()}
                            }
                            CheckBox { text: "Show agent sidebar"; checked: settings.showAgent; onToggled: settings.showAgent = checked }
                            Item { Layout.fillHeight: true }
                        }
                    }
                }
                SplitView {
                    orientation: Qt.Vertical; SplitView.fillWidth: true; SplitView.minimumWidth: 270
                    handle: ResizeHandle { vertical: true }
                    ColumnLayout {
                        SplitView.fillHeight: true; SplitView.minimumHeight: 120; spacing: 0
                        EditorTabs {
                            Layout.fillWidth: true; tabs: tabs; selected: win.selected
                            onActivated: i => {win.cancel(win.inspecting); win.inspecting = 0; win.activate(i)}
                            onClosed: i => win.closeTab(i); onPinned: i => win.pinTab(i)
                            onAlternate: i => {
                                const t = tabs.get(i), data = win.snapshots.get(t.key)
                                if (t.view === "Diff" || data?.exists) win.showSnapshot(t.view === "Diff" ? "Remote" : "Diff",data)
                                else win.note = "This resource has no local definition"
                            }
                        }
                        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
                        Item {
                            Layout.fillWidth: true; Layout.fillHeight: true
                            TerminalEditor {
                                id: surface; anchors.fill: parent
                                sessionId: win.view === "Local" ? win.activeTab?.session || 0 : 0
                                editable: !!win.activeTab?.editable
                                onExited: id => {
                                    if (win.activeTab?.session === id) win.editorExited(id)
                                }
                                onSaveRequested: win.saveConfig()
                            }
                            Document {
                                id: document; anchors.fill: parent
                                visible: win.view === "Remote" || win.view === "Local" && !surface.sessionId
                                syntax: win.filePath.split(".").pop().toLowerCase()
                                source: win.view === "Remote" ? win.snapshot?.content || "" : win.fallbackText
                            }
                            Comparison { anchors.fill: parent; visible: win.view === "Diff"; snapshot: visible ? win.snapshot : null }
                            ResourceMap {
                                id: mapView; anchors.fill: parent; visible: win.view === "Map"
                                onDefinitionRequested: (path,stamp,line) => {
                                    const r = JSON.parse(Backend.mapSource(path,stamp))
                                    if (r.error) {win.error(r.error); return}
                                    win.openFile(path,r.data.current ? line : 0)
                                    if (!r.data.current) win.note = "File changed since the map scan"
                                }
                            }
                            ManageConnectors {
                                id: connectors; anchors.fill: parent; visible: win.view === "Connectors"
                                prefixes: win.project?.prefixes || ({}); catalogue: JSON.parse(Backend.catalogue())
                                installations: win.installations; installing: !!win.installJob; configError: win.project?.configError || ""
                                onChange: (action,prefix,name) => win.configure(action,prefix,name)
                                onLoadContexts: prefix => {
                                    const r = JSON.parse(Backend.kubeContexts(prefix))
                                    connectors.showContexts(r.data,r.error || "")
                                }
                                onSetContext: (prefix,context) => {
                                    const r = JSON.parse(Backend.setKubeContext(prefix,context))
                                    if (r.error) { win.error(r.error); return }
                                    win.applyConfig(r.data)
                                    win.note = "Updated Kubernetes context"
                                }
                                onInstall: win.install(); onOpenConfig: win.openFile("autoschematic.ron")
                            }
                            Label { anchors.centerIn: parent; visible: !win.activeTab; text: "Select a file to inspect"; color: Theme.muted }
                        }
                    }
                    OutputPane { id: output; visible: win.outputVisible; SplitView.preferredHeight: 172; SplitView.minimumHeight: 78; onDismissed: win.outputVisible = false; onProblem: message => win.error(message) }
                }
                AgentPane {
                    id: agentPane
                    visible: settings.showAgent
                    SplitView.preferredWidth: win.width < 900 ? 270 : 350
                    SplitView.minimumWidth: 250; SplitView.maximumWidth: Math.max(280,win.width * 0.48)
                    onDismissed: settings.showAgent = false
                    onShowOutput: win.showOutput()
                    onAction: payload => win.agentAction(payload)
                }
            }
        }
        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
        Rectangle {
            Layout.fillWidth: true; implicitHeight: 27; color: Theme.bar
            RowLayout {
                anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 8; spacing: 7
                Glyph { shape: "branch"; Layout.preferredWidth: 13; Layout.preferredHeight: 13 }
                Label { text: win.project?.branch || ""; color: Theme.secondary; font.family: Theme.mono; font.pixelSize: 11 }
                Label { Layout.fillWidth: true; Layout.leftMargin: 8; text: win.note || win.filePath; textFormat: Text.PlainText; elide: Text.ElideMiddle; color: Theme.muted; font.pixelSize: 11 }
                Tool { visible: !!win.scanJob || !!win.inspecting || !!win.listing; text: "Cancel"; implicitHeight: 22; onClicked: {
                    win.cancel(win.scanJob); win.cancel(win.inspecting); win.cancel(win.listing)
                    win.scanJob = win.inspecting = win.listing = 0; win.note = win.listMessage = "Cancelled"; explorer.refreshFiles()
                } }
                Glyph {
                    id: editorLock
                    visible: win.view === "Local"
                    shape: win.activeTab?.editable ? "unlock" : "lock"
                    ink: win.configDirty && win.activeTab?.editable ? Theme.warning : Theme.muted
                    Layout.preferredWidth: 14
                    Layout.preferredHeight: 14
                    Accessible.name: win.activeTab?.editable ? win.configDirty ? "Unsaved configuration" : "Editable" : "Read-only"
                    HoverHandler { id: lockHover }
                    ToolTip.visible: lockHover.hovered
                    ToolTip.text: editorLock.Accessible.name
                }
                Tool { text: win.outputVisible ? "Hide panel" : "Show " + output.current.toLowerCase(); implicitHeight: 24; onClicked: win.outputVisible = !win.outputVisible }
            }
        }
    }
}
