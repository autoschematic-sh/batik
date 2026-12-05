import QtQuick
import Batik.Terminal

FocusScope {
    id: editor
    required property int sessionId
    property bool editable: false
    signal exited(int id)
    signal saveRequested
    visible: sessionId > 0
    function focusTerminal() { if (visible) surface.forceActiveFocus() }
    TerminalSurface {
        id: surface
        anchors.fill: parent; anchors.margins: 10
        sessionId: editor.sessionId
        fontFamily: Theme.mono
        hostSave: editor.editable
        Accessible.name: editor.editable ? "Configuration editor" : "Read-only Neovim"
        onSaveRequested: editor.saveRequested()
        onProcessChanged: if (sessionId && !running) Qt.callLater(() => {
            if (sessionId && !running) editor.exited(sessionId)
        })
    }
}
