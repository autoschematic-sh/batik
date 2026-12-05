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
    property string current: "Output"
    property int terminalId: 0
    property int outputId: 0
    property int errorsId: 0
    property string configError: ""
    property var diagnostics: []
    property string errorLog: ""

    function reset() {
        current = "Output"
        terminalId = 0
        Backend.closeTerminal()
        Backend.clearOutput()
        configError = ""
        diagnostics = []
        errorLog = ""
        updateErrors()
    }
    function startTerminal() {
        const response = JSON.parse(Backend.openTerminal())
        if (response.error)
            problem(response.error)
        else
            terminalId = response.data
    }
    function showTerminal() {
        current = "Terminal"
        if (!terminalId)
            startTerminal()
        Qt.callLater(() => {
            if (pane.visible && pane.current === "Terminal" && pane.terminalId)
                terminal.forceActiveFocus()
        })
    }
    function append(text, heading = false) {
        if (text) Backend.appendOutput(text, heading)
    }
    function appendError(text) {
        if (!text) return
        errorLog = (errorLog + text + "\n").slice(-65536)
        updateErrors()
    }
    function setConfigError(text) {
        if (configError === text) return
        configError = text
        updateErrors()
    }
    function setDiagnostics(entries) {
        diagnostics = entries
        updateErrors()
    }
    function updateErrors() {
        const levels = ["", "Error", "Warning", "Info", "Hint"]
        const entries = diagnostics.map(d => d.path + ":" + d.line + ":" + d.column
            + "  " + (levels[d.severity] || "Diagnostic") + "  " + d.message).join("\n")
        const text = [errorLog.trim(), entries, configError].filter(Boolean).join("\n\n")
        Backend.setErrors(text || "No diagnostics or errors", !!text)
    }
    Component.onCompleted: {
        const sessions = JSON.parse(Backend.panelSessions())
        outputId = sessions.output
        errorsId = sessions.errors
        updateErrors()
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
                    framed: pane.current === text
                    implicitHeight: 24
                    onClicked: pane.current = text
                }
                Tool {
                    text: "Errors"
                    framed: pane.current === text
                    implicitHeight: 24
                    onClicked: pane.current = text
                }
                Tool {
                    text: "Terminal"
                    framed: pane.current === text
                    implicitHeight: 24
                    onClicked: pane.showTerminal()
                }
                Label {
                    Layout.fillWidth: true
                    color: Theme.muted
                    text: pane.current === "Terminal" && pane.terminalId && !terminal.running
                        ? "Exited (" + terminal.exitStatus + ")" : ""
                }
                Tool {
                    text: "Clear"
                    visible: pane.current !== "Terminal"
                    implicitHeight: 24
                    onClicked: {
                        if (pane.current === "Output") Backend.clearOutput()
                        else { pane.errorLog = ""; pane.updateErrors() }
                    }
                }
                Tool {
                    text: "Start shell"
                    visible: pane.current === "Terminal" && (!pane.terminalId || !terminal.running)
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
        TerminalSurface {
            visible: pane.current === "Output"
            Layout.margins: 9
            sessionId: pane.outputId
            fontFamily: Theme.mono
            readOnly: true
            Layout.fillWidth: true
            Layout.fillHeight: true
            Accessible.name: "Output"
        }
        TerminalSurface {
            visible: pane.current === "Errors"
            Layout.margins: 9
            sessionId: pane.errorsId
            fontFamily: Theme.mono
            readOnly: true
            Layout.fillWidth: true
            Layout.fillHeight: true
            Accessible.name: "Errors and diagnostics"
        }
        TerminalSurface {
            id: terminal
            visible: pane.current === "Terminal"
            Layout.margins: 9
            sessionId: pane.terminalId
            fontFamily: Theme.mono
            Layout.fillWidth: true
            Layout.fillHeight: true
            Accessible.name: "Project terminal"
        }
    }
}
