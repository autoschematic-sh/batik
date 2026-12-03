import QtQuick
import Batik.Terminal

FocusScope {
    id: editor
    required property int sessionId
    signal exited(int id)
    visible: sessionId > 0
    function focusTerminal() { if (visible) surface.forceActiveFocus() }
    TerminalSurface {
        id: surface
        anchors.fill: parent; anchors.margins: 10
        sessionId: editor.sessionId
        fontFamily: Theme.mono
        Accessible.name: "Read-only Neovim"
        onProcessChanged: if (sessionId && !running) Qt.callLater(() => {
            if (sessionId && !running) editor.exited(sessionId)
        })
    }
}
