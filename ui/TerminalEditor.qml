import QtQuick
import Batik.Terminal
import batik

FocusScope {
    id: editor
    property int sessionId: 0
    readonly property bool active: sessionId !== 0
    property string editorName: ""
    property bool managed: false
    property bool ready: false
    property bool dirty: false
    property bool exited: false
    readonly property bool pendingInput: settling.running
    readonly property bool canSave: active && (managed ? ready && !exited : exited)
    readonly property bool unsaved: active && (managed ? dirty || pendingInput : true)
    signal saved(string content)
    signal finished()
    signal problem(string message)
    visible: active
    Accessible.role: Accessible.EditableText
    Accessible.name: editorName ? editorName + " editor" : "Terminal editor"

    function start(path, text, command) {
        const r = JSON.parse(Backend.openEditor(path, text, command))
        if (r.error) {
            problem(r.error)
            return
        }
        editorName = r.data.name
        managed = r.data.managed
        dirty = false
        ready = false
        exited = false
        sessionId = r.data.id
        surface.forceActiveFocus()
    }
    function stop() {
        if (active) {
            sessionId = 0
            Backend.closeEditor()
        }
        dirty = false
        ready = false
        exited = false
        settling.stop()
    }
    function save() {
        if (!canSave)
            return
        const r = JSON.parse(Backend.saveEditor())
        if (r.error)
            problem(r.error)
        else
            handle(r.data)
    }
    function handle(events) {
        for (const change of events) {
            if (!active)
                return
            switch (change.event) {
            case "ready": ready = true; break
            case "dirty": dirty = change.modified; break
            case "saved": settling.stop(); saved(change.content); break
            case "problem": problem(change.message); break
            case "exited": exited = true; break
            case "finished": finished(); return
            }
        }
    }

    Timer { id: settling; interval: 180 }
    Timer {
        interval: 40
        running: editor.active && !editor.exited
        repeat: true
        onTriggered: {
            const response = Backend.pollEditor()
            if (response)
                editor.handle(JSON.parse(response))
        }
    }
    TerminalSurface {
        id: surface
        anchors.fill: parent
        sessionId: editor.sessionId
        fontFamily: Theme.mono
        hostSave: editor.managed
        onSaveRequested: editor.save()
        onInputSent: if (editor.managed) settling.restart()
    }
}
