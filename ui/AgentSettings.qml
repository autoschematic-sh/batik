pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Dialog {
    id: settings
    property var state
    readonly property var chat: state?.selected
    readonly property var accounts: state?.accounts || ({})
    readonly property bool busy: !!accounts.busy
    readonly property string provider: chat?.provider || ""
    readonly property var profiles: Object.entries(accounts.profiles || ({})).map(([client,p]) => ({
        client: client, label: (p.email || p.subject) + " · " + client.slice(-6), connected:p.connected
    }))
    property string validation: ""
    signal action(var payload)
    title: "Agent settings"
    modal: true
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(472, parent ? parent.width - 24 : 448)
    height: Math.min(540, parent ? parent.height - 24 : 516)
    standardButtons: Dialog.Close

    function account(command) { validation = ""; action({action:"account",command:command}) }
    function budget() {
        const number = field => field.text.trim() === "" ? null : Number(field.text.trim())
        const limit = number(cap), input = number(inputPrice), output = number(outputPrice)
        if ((limit !== null && (!Number.isFinite(limit) || limit < 0)) || (input === null) !== (output === null)
                || [input,output].some(x => x !== null && (!Number.isFinite(x) || x < 0))) {
            validation = "Enter a non-negative limit and both model rates, or leave the fields empty."
            return
        }
        validation = ""
        action({action:"budget", limit:limit, rates:input === null ? null : {input:input,output:output}})
    }
    onOpened: {
        validation = ""
        secret.clear()
        base.text = accounts.base || ""
        cap.text = chat?.spending?.limit?.toString() || ""
        inputPrice.text = state?.rates?.input?.toString() || ""
        outputPrice.text = state?.rates?.output?.toString() || ""
    }
    onClosed: secret.clear()

    contentItem: ColumnLayout {
        spacing: 8
        TabBar {
            id: tabs
            Layout.fillWidth: true
            TabButton { text: "Connection" }
            TabButton { text: "Usage & limits" }
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            ColumnLayout {
                width: parent.width
                spacing: 10
                Label {
                    Layout.fillWidth: true
                    text: settings.state?.providers?.find(p => p.id === settings.provider)?.label || ""
                    color: Theme.ink; font.bold: true
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: tabs.currentIndex === 0
                    spacing: 8
                    ColumnLayout {
                        Layout.fillWidth: true
                        visible: settings.provider === "open_ai"
                        Label {
                            Layout.fillWidth: true
                            text: settings.accounts.active ? "ChatGPT · " + (settings.accounts.profiles[settings.accounts.active]?.email || "Signed in") : "Use your ChatGPT plan"
                            textFormat: Text.PlainText; color: Theme.secondary; wrapMode: Text.Wrap
                        }
                        Tool {
                            text: "Continue with ChatGPT"; framed: true
                            enabled: !settings.busy
                            onClicked: settings.account({operation:"sign_in",client:null})
                        }
                        Repeater {
                            model: settings.profiles
                            RowLayout {
                                id: profile
                                required property var modelData
                                Layout.fillWidth: true
                                Label {
                                    Layout.fillWidth: true; text: profile.modelData.label
                                    textFormat: Text.PlainText; wrapMode: Text.WrapAnywhere; color: Theme.secondary
                                }
                                Tool {
                                    visible: settings.accounts.active !== profile.modelData.client
                                    text: profile.modelData.connected ? "Use" : "Sign in"
                                    enabled: !settings.busy
                                    onClicked: settings.account({operation:profile.modelData.connected ? "use_account" : "sign_in",client:profile.modelData.client})
                                }
                                Tool {
                                    text: "Sign out"; visible: profile.modelData.connected; enabled: !settings.busy
                                    onClicked: settings.account({operation:"sign_out",client:profile.modelData.client})
                                }
                            }
                        }
                        Tool {
                            text: "Use OpenAI API billing"
                            visible: !!settings.accounts.active; enabled: !settings.busy
                            onClicked: settings.account({operation:"use_account",client:null})
                        }
                    }
                    RowLayout {
                        visible: settings.provider === "anthropic"
                        Tool {
                            text: settings.accounts.claude_login ? "Sign out of Claude Console" : settings.accounts.claude_linked ? "Use Claude Console" : "Sign in to Claude Console"
                            framed: true; enabled: !settings.busy
                            onClicked: settings.account({operation:settings.accounts.claude_login ? "claude_logout" : settings.accounts.claude_linked ? "use_claude_login" : "claude_login"})
                        }
                        Tool { text: "CLI setup ↗"; onClicked: Qt.openUrlExternally("https://platform.claude.com/docs/en/cli-sdks-libraries/cli/authentication") }
                    }
                    TextField {
                        id: base
                        Layout.fillWidth: true; visible: settings.provider === "compatible"
                        placeholderText: "API base URL"; Accessible.name: placeholderText
                    }
                    TextField {
                        id: secret
                        objectName: "agentApiKey"
                        Layout.fillWidth: true; echoMode: TextInput.Password
                        placeholderText: settings.provider === "compatible" ? "API key (optional)" : "API key"
                        Accessible.name: placeholderText
                    }
                    RowLayout {
                        Tool {
                            text: "Save connection"; primary: true
                            enabled: !settings.busy && (settings.provider === "compatible" ? !!base.text.trim() : !!secret.text.trim())
                            onClicked: {
                                settings.account({operation:"save_key",provider:settings.provider,key:secret.text,base:settings.provider === "compatible" ? base.text : null})
                                secret.clear()
                            }
                        }
                        Tool {
                            text: "Get API key ↗"; visible: settings.provider !== "compatible"
                            onClicked: Qt.openUrlExternally(settings.provider === "anthropic" ? "https://platform.claude.com/settings/keys" : "https://platform.openai.com/api-keys")
                        }
                    }
                    RowLayout {
                        Tool {
                            text: "Refresh models"; framed: true; enabled: !settings.busy
                            onClicked: settings.account({operation:"models",provider:settings.provider})
                        }
                        Tool {
                            text: "Forget connection"
                            visible: (settings.accounts.stored || []).includes(settings.provider) || (settings.provider === "compatible" && settings.accounts.saved_base)
                            enabled: !settings.busy
                            onClicked: settings.account({operation:"forget_key",provider:settings.provider})
                        }
                    }
                    Label {
                        Layout.fillWidth: true; text: settings.validation || settings.accounts.message || (settings.busy ? "Connecting…" : "")
                        visible: !!text; textFormat: Text.PlainText; color: Theme.secondary; wrapMode: Text.Wrap
                    }
                    Tool {
                        visible: settings.busy && settings.accounts.cancellable; text: "Cancel sign-in"
                        onClicked: settings.action({action:"cancel_connection"})
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: tabs.currentIndex === 1
                    spacing: 8
                    Label {
                        Layout.fillWidth: true
                        text: "Estimated API spend in this conversation  $" + ((settings.chat?.spending?.spent_micros || 0) / 1000000).toFixed(4)
                        wrapMode: Text.Wrap; color: Theme.ink
                    }
                    Label {
                        Layout.fillWidth: true
                        text: "Reserved for requests with unconfirmed usage  $" + ((settings.chat?.spending?.held_micros || 0) / 1000000).toFixed(4)
                        visible: !!settings.chat?.spending?.held_micros; wrapMode: Text.Wrap; color: Theme.secondary
                    }
                    Label {
                        Layout.fillWidth: true
                        text: "Requests without a dollar estimate  " + (settings.chat?.spending?.unpriced || 0)
                        visible: !!settings.chat?.spending?.unpriced; wrapMode: Text.Wrap; color: Theme.secondary
                    }
                    Repeater {
                        model: Object.entries(settings.chat?.spending?.by_model || ({}))
                        Label {
                            required property var modelData
                            Layout.fillWidth: true; wrapMode: Text.Wrap; textFormat: Text.PlainText; color: Theme.secondary
                            text: modelData[0] + "   $" + (modelData[1] / 1000000).toFixed(4)
                        }
                    }
                    Tool {
                        text: "ChatGPT plan usage & limits ↗"; visible: settings.provider === "open_ai" && !!settings.accounts.active
                        onClicked: Qt.openUrlExternally("https://chatgpt.com/settings/usage")
                    }
                    Label { text: "Conversation spending limit (USD)"; color: Theme.secondary }
                    TextField { id: cap; objectName: "agentBudget"; Layout.fillWidth: true; placeholderText: "Unlimited"; Accessible.name: "Conversation spending limit in USD" }
                    Label {
                        Layout.fillWidth: true; wrapMode: Text.Wrap
                        text: "Custom rates for " + (settings.chat?.model || "this model") + " (USD per million tokens)"
                        textFormat: Text.PlainText; color: Theme.secondary
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        TextField { id: inputPrice; Layout.fillWidth: true; Layout.preferredWidth: 100; placeholderText: "Input"; Accessible.name: "Input rate" }
                        TextField { id: outputPrice; Layout.fillWidth: true; Layout.preferredWidth: 100; placeholderText: "Output"; Accessible.name: "Output rate" }
                    }
                    RowLayout {
                        Tool { text: "Save budget"; primary: true; onClicked: settings.budget() }
                        Label { text: settings.validation; visible: !!text; color: settings.validation === "Budget saved." ? Theme.secondary : Theme.warning; wrapMode: Text.Wrap; Layout.fillWidth: true }
                    }
                }
            }
        }
    }
}
