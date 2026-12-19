pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: pane
    color: Theme.sidebar
    property var chatState: null
    property string problem: ""
    property string partialText: ""
    property var expandedTools: ({})
    property bool searching: false
    property int jumpTo: -1
    property var expandedPlans: ({})
    property var drafts: ({})
    readonly property var conversation: chatState?.selected || null
    readonly property var providers: chatState?.providers || []
    readonly property var providerInfo: providers.find(p => p.id === conversation?.provider)
    readonly property bool active: !!chatState?.running && chatState.running === conversation?.id
    readonly property bool idle: !chatState?.running
    readonly property string phase: chatState?.phase || ""
    signal dismissed()
    signal showOutput()
    signal action(var payload)

    function submit() {
        if (idle && input.text.trim()) action({action:"send",text:input.text})
    }

    function reviewPaths(paths) {
        searching = false
        transcript.positionViewAtEnd()
        action({action:"plan", paths:paths})
    }

    function sent() { input.clear() }
    function actionFeedback(kind, error) {
        problem = error || ""
        if (agentSettings.visible && ["budget","account"].includes(kind))
            agentSettings.validation = error || (kind === "budget" ? "Budget saved." : "")
    }

    function showConversation(next) {
        const follow = next.selected.id !== conversation?.id || transcript.atYEnd
        if (next.selected.id !== conversation?.id) {
            if (conversation && next.chats.some(c => c.id === conversation.id))
                drafts[conversation.id] = input.text
            input.text = drafts[next.selected.id] || ""
            delete drafts[next.selected.id]
        }
        chatState = next
        partialText = next.partial || ""
        if (jumpTo >= 0) {
            const index = jumpTo
            jumpTo = -1
            Qt.callLater(() => transcript.positionViewAtIndex(index,ListView.Beginning))
        } else if (follow) Qt.callLater(() => transcript.positionViewAtEnd())
    }

    function appendDelta(id, text) {
        if (conversation?.id !== id) return
        const follow = transcript.atYEnd
        partialText += text
        if (follow) Qt.callLater(() => transcript.positionViewAtEnd())
    }

    function reset() {
        agentSettings.close()
        editDialog.close()
        chatState = null
        partialText = ""
        searching = false
        search.clear()
        problem = ""
        expandedPlans = ({})
        expandedTools = ({})
        drafts = ({})
        input.clear()
    }

    function dialog(actionName, title, index = -1, value = "") {
        editDialog.actionName = actionName
        editDialog.title = title
        editDialog.messageIndex = index
        editText.text = value
        editDialog.open()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 38
            Layout.leftMargin: 12
            Layout.rightMargin: 6
            Glyph { shape: "agent"; ink: Theme.secondary; Layout.preferredWidth: 16; Layout.preferredHeight: 16 }
            Label { Layout.fillWidth: true; text: "Agent"; color: Theme.ink; font.weight: Font.DemiBold }
            Tool {
                glyph: "plus"
                hint: "New conversation"
                enabled: !!pane.chatState
                onClicked: pane.action({action:"new"})
            }
            Tool { text: "Settings"; enabled: !!pane.conversation && pane.idle; onClicked: agentSettings.open() }
            Tool { glyph: "close"; hint: "Hide agent sidebar"; onClicked: pane.dismissed() }
        }

        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: 8
            spacing: 5
            WorkbenchCombo {
                id: chats
                Layout.fillWidth: true
                model: pane.chatState?.chats || []
                textRole: "title"
                currentIndex: model.findIndex(row => row.id === pane.conversation?.id)
                Accessible.name: "Conversation history"
                onActivated: index => pane.action({action:"select",id:model[index].id})
            }
            Tool {
                text: "Search"; hint: "Search project conversations"; framed: true
                enabled: !!pane.conversation
                onClicked: {
                    pane.searching = !pane.searching
                    if (pane.searching) search.forceActiveFocus()
                }
            }
            Tool {
                id: historyMenuButton
                text: "⋯"
                hint: "Conversation actions"
                framed: true
                enabled: !!pane.conversation
                onClicked: historyMenu.popup(historyMenuButton,0,height)
                WorkbenchMenu {
                    id: historyMenu
                    Action { text: "Rename conversation"; onTriggered: pane.dialog("rename","Rename conversation",-1,pane.conversation.title) }
                    Action { text: "Delete conversation"; enabled: !pane.active; onTriggered: pane.dialog("delete","Delete conversation?") }
                }
            }
        }

        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
        ColumnLayout {
            Layout.fillWidth: true; Layout.fillHeight: true; Layout.margins: 8
            visible: pane.searching
            TextField {
                id: search
                objectName: "agentSearch"
                Layout.fillWidth: true; placeholderText: "Search this project’s conversations"; Accessible.name: placeholderText
                onTextChanged: searchDelay.restart()
                Keys.onEscapePressed: pane.searching = false
                Timer {
                    id: searchDelay; interval: 140
                    onTriggered: if (pane.chatState) pane.action({action:"search",query:search.text})
                }
            }
            Label {
                Layout.fillWidth: true
                visible: !!search.text.trim() && !(pane.chatState?.results || []).length
                text: "No matching conversations"; color: Theme.muted
            }
            ListView {
                Layout.fillWidth: true; Layout.fillHeight: true; clip: true; spacing: 3
                model: pane.chatState?.results || []
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    id: hit
                    required property var modelData
                    width: ListView.view.width
                    contentItem: ColumnLayout {
                        Label { text: hit.modelData.title; textFormat: Text.PlainText; color: Theme.ink; font.bold: true; Layout.fillWidth: true; elide: Text.ElideRight }
                        Label { text: hit.modelData.snippet; textFormat: Text.PlainText; color: Theme.secondary; Layout.fillWidth: true; wrapMode: Text.Wrap; maximumLineCount: 2; elide: Text.ElideRight }
                    }
                    onClicked: {
                        pane.searching = false
                        pane.jumpTo = modelData.index ?? -1
                        pane.action({action:"select",id:modelData.id})
                    }
                }
            }
        }
        Item {
            visible: !pane.searching
            Layout.fillWidth: true
            Layout.fillHeight: true

            Label {
                anchors.centerIn: parent
                width: parent.width - 25
                visible: transcript.count === 0 && !!pane.conversation
                text: "Ask about this project or right-click a resource in Files to review a plan."
                color: Theme.muted
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
            }
            ListView {
                id: transcript
                anchors.fill: parent
                anchors.margins: 8
                clip: true
                spacing: 9
                boundsBehavior: Flickable.StopAtBounds
                model: pane.conversation?.entries || []
                ScrollBar.vertical: ScrollBar {}
                footer: TextEdit {
                    objectName: "agentStream"
                    width: transcript.width - 12
                    height: visible ? implicitHeight + 8 : 0
                    visible: !!pane.partialText
                    text: pane.partialText; textFormat: TextEdit.PlainText; readOnly: true; selectByMouse: true
                    color: Theme.ink; font.pixelSize: 12; wrapMode: TextEdit.Wrap
                }
                delegate: Loader {
                    id: row
                    required property int index
                    required property var modelData
                    readonly property var entry: modelData
                    readonly property string planKey: pane.conversation?.id + "/" + index
                    width: ListView.view.width - 5
                    sourceComponent: entry.kind === "plan" ? planRow : messageRow

                    Component {
                        id: planRow
                        AgentPlan {
                            review: row.entry.review
                            canReplan: pane.idle
                            onReplan: pane.reviewPaths(review.rows.map(r => r.path))
                            canDecide: pane.active && pane.phase === "review"
                            expanded: !!pane.expandedPlans[row.planKey]
                            onToggleDetails: {
                                const next = Object.assign({},pane.expandedPlans)
                                next[row.planKey] = !expanded
                                pane.expandedPlans = next
                            }
                            onDecide: approve => pane.action({action:"decide",id:review.id,approve:approve})
                        }
                    }

                    Component {
                        id: messageRow
                        Rectangle {
                            id: bubble
                            readonly property bool user: row.entry.kind === "user"
                            readonly property bool tool: row.entry.kind === "tool"
                            radius: 4
                            color: user ? Theme.selected : tool ? Theme.bar : "transparent"
                            implicitHeight: message.implicitHeight + 14

                            ColumnLayout {
                                id: message
                                anchors.fill: parent
                                anchors.margins: 7
                                spacing: 3
                                RowLayout {
                                    Layout.fillWidth: true
                                    visible: row.entry.kind !== "notice"
                                    Label {
                                        Layout.fillWidth: true
                                        text: bubble.user ? "You" : bubble.tool ? row.entry.label : "Agent"
                                        textFormat: Text.PlainText
                                        color: Theme.secondary
                                        font.weight: Font.DemiBold
                                        font.pixelSize: 11
                                        wrapMode: Text.Wrap
                                    }
                                    Tool {
                                        text: "Edit"
                                        visible: row.entry.kind === "user" && pane.idle
                                        implicitHeight: 22
                                        onClicked: pane.dialog("edit","Edit message",row.index,row.entry.text)
                                    }
                                    Tool {
                                        text: pane.expandedTools[row.planKey] ? "Hide result" : "Result"
                                        visible: row.entry.kind === "tool" && !!row.entry.result
                                        implicitHeight: 22
                                        onClicked: {
                                            const next = Object.assign({},pane.expandedTools)
                                            next[row.planKey] = !next[row.planKey]
                                            pane.expandedTools = next
                                        }
                                    }
                                    Tool {
                                        text: "Output"
                                        visible: row.entry.kind === "tool"
                                        implicitHeight: 22
                                        onClicked: pane.showOutput()
                                    }
                                }
                                TextEdit {
                                    Layout.fillWidth: true
                                    visible: row.entry.kind === "tool" && !!pane.expandedTools[row.planKey]
                                    text: visible ? JSON.stringify({arguments:row.entry.arguments,result:row.entry.result},null,2) : ""
                                    textFormat: TextEdit.PlainText; readOnly: true; selectByMouse: true
                                    wrapMode: TextEdit.WrapAnywhere; color: Theme.secondary; font.family: Theme.mono; font.pixelSize: 11
                                }
                                TextEdit {
                                    Layout.fillWidth: true
                                    text: row.entry.kind === "tool"
                                        ? row.entry.status === "running" ? "Running…" : row.entry.message
                                        : row.entry.text
                                    textFormat: TextEdit.PlainText
                                    color: row.entry.kind === "notice" || row.entry.status === "failed" ? Theme.warning : Theme.ink
                                    wrapMode: TextEdit.Wrap
                                    readOnly: true
                                    selectByMouse: true
                                    font.family: Theme.sans
                                    font.pixelSize: 12
                                }
                            }
                        }
                    }
                }
            }
        }

        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: 8
            spacing: 5
            Label {
                Layout.fillWidth: true
                visible: text.length > 0
                text: pane.problem || pane.chatState?.storage_error || (!pane.providerInfo?.ready ? pane.providerInfo?.setup || "" : "")
                textFormat: Text.PlainText
                color: pane.problem || pane.chatState?.storage_error ? Theme.warning : Theme.muted
                wrapMode: Text.Wrap
                font.pixelSize: 11
            }

            RowLayout {
                Layout.fillWidth: true
                visible: !!pane.conversation
                spacing: 5
                WorkbenchCombo {
                    Layout.fillWidth: true
                    model: pane.providers
                    textRole: "label"
                    currentIndex: model.findIndex(p => p.id === pane.conversation?.provider)
                    enabled: !pane.active
                    Accessible.name: "Agent provider"
                    onActivated: index => pane.action({action:"model",provider:model[index].id,model:""})
                }
                WorkbenchCombo {
                    Layout.fillWidth: true
                    readonly property var presets: pane.providerInfo?.catalog?.length ? pane.providerInfo.catalog
                        : (pane.providerInfo?.models || []).map(id => ({id:id,label:id}))
                    model: {
                        const values = presets.slice()
                        const current = pane.conversation?.model || ""
                        if (current && !values.some(x => x.id === current)) values.push({id:current,label:current})
                        values.push({id:"",label:"Custom…"})
                        return values
                    }
                    textRole: "label"
                    currentIndex: model.findIndex(x => x.id === (pane.conversation?.model || ""))
                    enabled: !pane.active
                    Accessible.name: "Agent model"
                    onActivated: index => {
                        if (!model[index].id) pane.dialog("model","Model ID",-1,pane.conversation.model)
                        else pane.action({action:"model",provider:pane.conversation.provider,model:model[index].id})
                    }
                }
            }

            CheckBox {
                objectName: "agentLocalEdits"
                visible: !!pane.conversation
                enabled: pane.idle
                checked: !!pane.conversation?.allow_edits
                text: "Allow local edits and installs"
                font.pixelSize: 12
                onToggled: pane.action({action:"local_edits",enabled:checked})
                ToolTip.visible: hovered
                ToolTip.text: "Applies to this conversation. Live operations always require review."
            }
            ScrollView {
                id: compose
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(108,Math.max(58,input.implicitHeight))
                visible: !!pane.conversation
                clip: true
                ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
                TextArea {
                    id: input
                    objectName: "agentComposer"
                    placeholderText: "Message the agent"
                    Accessible.name: placeholderText
                    placeholderTextColor: Theme.muted
                    selectByMouse: true
                    wrapMode: TextEdit.Wrap
                    color: Theme.ink
                    padding: 8
                    background: Rectangle { color: Theme.paper; border.color: input.activeFocus ? Theme.accent : Theme.line; radius: 3 }
                    Keys.onReturnPressed: event => {
                        if (event.modifiers & Qt.ShiftModifier) event.accepted = false
                        else { event.accepted = true; pane.submit() }
                    }
                    Keys.onEnterPressed: event => {
                        if (event.modifiers & Qt.ShiftModifier) event.accepted = false
                        else { event.accepted = true; pane.submit() }
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                visible: !!pane.conversation
                Label {
                    id: meter
                    Layout.fillWidth: true
                    readonly property var usage: pane.conversation?.usage
                    text: {
                        if (!pane.idle && !pane.active) return "Another conversation is active"
                        const phase = pane.active ? ({
                            thinking:"Thinking…",working:"Running Autoschematic…",review:"Awaiting approval",
                            applying:"Applying…",denying:"Denying…",stopping:"Stopping after this action…"
                        })[pane.phase] : ""
                        if (phase) return phase
                        if (!usage?.steps) return ""
                        const spending = pane.conversation.spending
                        const cost = pane.conversation.provider === "open_ai" && pane.chatState.accounts?.active ? " · ChatGPT plan"
                            : spending && spending.spent_micros > 0 ? " · $" + (spending.spent_micros / 1000000).toFixed(4)
                            : spending?.unpriced ? " · Cost unavailable" : ""
                        return Number(usage.input + usage.output).toLocaleString(Qt.locale(),"f",0) + " tokens · " + usage.elapsed + "s" + cost
                    }
                    Accessible.name: text
                    color: Theme.muted
                    font.pixelSize: 11
                    wrapMode: Text.Wrap
                    HoverHandler { id: meterHover }
                    ToolTip.visible: meterHover.hovered && !!meter.usage?.context
                    ToolTip.text: meter.usage?.context + " input tokens in the last model request"
                }
                Tool {
                    text: "Stop"
                    visible: pane.active && !["applying","denying","stopping"].includes(pane.phase)
                    framed: true
                    onClicked: pane.action({action:"stop"})
                }
                Tool {
                    text: "Send"
                    primary: true
                    visible: !pane.active
                    enabled: pane.idle && !!input.text.trim()
                    onClicked: pane.submit()
                }
            }
        }
    }

    AgentSettings { id: agentSettings; objectName: "agentSettings"; state: pane.chatState; onAction: payload => pane.action(payload) }

    Dialog {
        id: editDialog
        property string actionName: ""
        property int messageIndex: -1
        modal: true
        anchors.centerIn: parent
        width: Math.min(Math.max(290,pane.width - 20),410)
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: {
            standardButton(Dialog.Ok).text = ({rename:"Save", delete:"Delete", edit:"Save and resend", model:"Select"})[actionName]
            if (editText.visible) editText.forceActiveFocus()
        }
        onAccepted: {
            if (actionName === "edit") pane.action({action:"edit",index:messageIndex,text:editText.text})
            else if (actionName === "rename") pane.action({action:"rename",title:editText.text})
            else if (actionName === "model") pane.action({action:"model",provider:pane.conversation.provider,model:editText.text})
            else pane.action({action:"delete"})
        }
        ColumnLayout {
            width: parent.width
            Label {
                Layout.fillWidth: true
                visible: text.length > 0
                text: editDialog.actionName === "edit" ? "Later messages will be removed. Earlier working-tree and infrastructure changes still apply."
                    : editDialog.actionName === "delete" ? "Remove this conversation from Batik history?" : ""
                color: Theme.secondary
                wrapMode: Text.Wrap
            }
            TextArea {
                id: editText
                Layout.fillWidth: true
                Layout.preferredHeight: editDialog.actionName === "edit" ? 135 : implicitHeight
                visible: editDialog.actionName !== "delete"
                selectByMouse: true
                wrapMode: TextEdit.Wrap
                color: Theme.ink
                Accessible.name: editDialog.title
            }
        }
    }
}
