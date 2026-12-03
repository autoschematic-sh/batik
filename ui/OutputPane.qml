import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Batik.Terminal
import batik

Rectangle {
    id: pane
    color: Theme.paper
    signal dismissed
    signal problem(string message)
    property bool terminalSelected: false
    property int terminalId: 0
    property string transcript: ""
    function resetTerminal() {
        terminalId = 0
        terminalSelected = false
        Backend.closeTerminal()
    }
    function startTerminal() {
        const response = JSON.parse(Backend.openTerminal())
        if (response.error)
            problem(response.error)
        else
            terminalId = response.data
    }
    function showTerminal() {
        terminalSelected = true
        if (!terminalId)
            startTerminal()
        Qt.callLater(() => {
            if (pane.visible && pane.terminalSelected && pane.terminalId)
                terminal.forceActiveFocus()
        })
    }
    function append(text) {
        if (!text)
            return
        const atEnd = scroll.contentY >= scroll.contentHeight - scroll.height - 3
        transcript = (transcript + text).slice(-131072)
        if (atEnd)
            Qt.callLater(() => scroll.contentY = Math.max(0, scroll.contentHeight - scroll.height))
    }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 30
            color: Theme.bar
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 8
                Tool {
                    text: "Output"
                    framed: !pane.terminalSelected
                    implicitHeight: 24
                    onClicked: pane.terminalSelected = false
                }
                Tool {
                    text: "Terminal"
                    framed: pane.terminalSelected
                    implicitHeight: 24
                    onClicked: pane.showTerminal()
                }
                Label {
                    Layout.fillWidth: true
                    color: Theme.muted
                    text: pane.terminalSelected && pane.terminalId && !terminal.running
                        ? "Exited (" + terminal.exitStatus + ")" : ""
                }
                Tool {
                    text: "Clear"
                    visible: !pane.terminalSelected
                    implicitHeight: 24
                    onClicked: pane.transcript = ""
                }
                Tool {
                    text: "Start shell"
                    visible: pane.terminalSelected && (!pane.terminalId || !terminal.running)
                    implicitHeight: 24
                    onClicked: {
                        pane.startTerminal()
                        if (pane.terminalId)
                            terminal.forceActiveFocus()
                    }
                }
                Tool {
                    text: "Hide"
                    implicitHeight: 24
                    onClicked: pane.dismissed()
                }
            }
        }
        Flickable {
            id: scroll
            visible: !pane.terminalSelected
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            contentWidth: width
            contentHeight: log.height + 16
            ScrollBar.vertical: ScrollBar {}
            TextEdit {
                id: log
                x: 14
                y: 8
                width: Math.max(0, scroll.width - 36)
                readOnly: true
                selectByMouse: true
                selectByKeyboard: true
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.WrapAnywhere
                font.family: Theme.mono
                font.pixelSize: 12
                color: Theme.secondary
                text: pane.transcript
            }
        }
        TerminalSurface {
            id: terminal
            visible: pane.terminalSelected
            Layout.margins: 9
            sessionId: pane.terminalId
            fontFamily: Theme.mono
            Layout.fillWidth: true
            Layout.fillHeight: true
            Accessible.name: "Project terminal"
        }
    }
}
