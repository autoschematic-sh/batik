pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: card
    required property var review
    property bool canDecide: false
    property bool expanded: false
    property bool canReplan: false
    readonly property int deletions: review.rows.filter(row => row.change === "Delete").length
    signal replan()
    signal toggleDetails()
    signal decide(bool approve)

    readonly property var statuses: ({
        pending: "Review plan",
        applying: "Applying plan",
        applied: "Plan applied",
        denied: "Plan denied",
        expired: "Plan expired",
        stale: "Plan changed",
        failed: "Apply stopped",
        blocked: "Plan blocked",
        no_changes: "No changes"
    })
    readonly property string status: review?.status || ""
    readonly property color statusColor: ["blocked", "stale", "failed", "expired"].includes(status)
        ? Theme.warning : status === "applied" || status === "pending" ? Theme.accent : Theme.secondary
    implicitHeight: inner.implicitHeight + 20
    color: Theme.paper
    radius: 4
    border.width: 1
    border.color: status === "pending" ? Theme.accent : Theme.line

    ColumnLayout {
        id: inner
        anchors.fill: parent
        anchors.margins: 10
        spacing: 8

        RowLayout {
            Layout.fillWidth: true
            Glyph { shape: "diff"; ink: card.statusColor; Layout.preferredWidth: 15; Layout.preferredHeight: 15 }
            Label {
                Layout.fillWidth: true
                text: card.statuses[card.status] || "Plan"
                color: card.statusColor
                font.weight: Font.DemiBold
            }
            Tool {
                text: card.expanded ? "Hide details" : "Details"
                visible: card.review.rows.some(row => row.operations.length || row.address || row.diff)
                implicitHeight: 24
                onClicked: card.toggleDetails()
            }
        }
        Label {
            Layout.fillWidth: true
            text: card.review.message
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: Theme.secondary
            font.pixelSize: 12
        }
        Label {
            Layout.fillWidth: true
            visible: card.status === "pending"
            text: "Uses saved working files, including unstaged changes."
            wrapMode: Text.Wrap
            color: Theme.secondary
            font.pixelSize: 11
        }
        Repeater {
            model: card.review.rows || []
            ColumnLayout {
                id: resource
                required property var modelData
                Layout.fillWidth: true
                spacing: 5

                Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
                RowLayout {
                    Layout.fillWidth: true
                    Label {
                        text: resource.modelData.change
                        color: ["Delete", "Blocked"].includes(resource.modelData.change) ? Theme.warning : Theme.accent
                        font.pixelSize: 11
                        font.weight: Font.DemiBold
                    }
                    Label {
                        Layout.fillWidth: true
                        text: resource.modelData.path
                        textFormat: Text.PlainText
                        color: Theme.ink
                        font.family: Theme.mono
                        font.pixelSize: 11
                        wrapMode: Text.WrapAnywhere
                    }
                }
                Label {
                    Layout.fillWidth: true
                    visible: text.length > 0
                    text: resource.modelData.connector ? resource.modelData.prefix + " · " + resource.modelData.connector : ""
                    textFormat: Text.PlainText
                    color: Theme.muted
                    font.pixelSize: 11
                    wrapMode: Text.WrapAnywhere
                }
                Label {
                    Layout.fillWidth: true
                    readonly property var outcome: resource.modelData.outcome
                    visible: !!outcome
                    text: !outcome ? "" : outcome.state === "skipped" ? "Skipped"
                        : (outcome.state === "applied" ? "Applied" : "Stopped") + " · "
                            + outcome.completed + " of " + resource.modelData.operations.length + " operations completed"
                    color: outcome?.state === "applied" ? Theme.accent : Theme.warning
                    font.pixelSize: 12
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    visible: card.expanded && text.length > 0
                    text: resource.modelData.address ? "Target " + resource.modelData.address : ""
                    textFormat: Text.PlainText
                    color: Theme.secondary
                    font.family: Theme.mono
                    font.pixelSize: 11
                    wrapMode: Text.WrapAnywhere
                }
                Label {
                    Layout.fillWidth: true
                    visible: text.length > 0
                    text: resource.modelData.issue || ""
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    color: Theme.warning
                    font.pixelSize: 12
                }

                Label {
                    Layout.fillWidth: true; visible: card.expanded && !!resource.modelData.diff
                    text: "Resource diff"; color: Theme.ink; font.weight: Font.DemiBold; font.pixelSize: 11
                }
                TextEdit {
                    Layout.fillWidth: true; visible: card.expanded && !!text
                    text: resource.modelData.diff || ""; textFormat: TextEdit.PlainText
                    font.family: Theme.mono; font.pixelSize: 11; color: Theme.secondary
                    readOnly: true; selectByMouse: true; wrapMode: TextEdit.WrapAnywhere
                }

                Repeater {
                    model: resource.modelData.operations || []
                    ColumnLayout {
                        id: operation
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 3
                        Label {
                            Layout.fillWidth: true
                            text: operation.modelData.friendly_message || "Connector operation"
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            color: Theme.ink
                            font.pixelSize: 12
                        }
                        TextEdit {
                            Layout.fillWidth: true
                            visible: card.expanded || !operation.modelData.friendly_message
                            text: operation.modelData.op_definition
                            textFormat: TextEdit.PlainText
                            wrapMode: TextEdit.Wrap
                            readOnly: true
                            selectByMouse: true
                            color: Theme.secondary
                            font.family: Theme.mono
                            font.pixelSize: 11
                        }
                        Label {
                            Layout.fillWidth: true
                            visible: card.expanded && operation.modelData.writes_outputs.length > 0
                            text: "Outputs " + operation.modelData.writes_outputs.join(", ")
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            color: Theme.muted
                            font.pixelSize: 11
                        }
                    }
                }
            }
        }
        Tool {
            text: "Plan again"
            hint: "Recheck all paths against live state and saved files without a model request"
            visible: card.canReplan && card.review.rows.length > 0 && !["pending","applying"].includes(card.status)
            framed: true
            onClicked: card.replan()
        }
        CheckBox {
            id: confirmDelete
            visible: card.status === "pending" && card.canDecide && card.deletions > 0
            text: "Confirm live deletions (" + card.deletions + ")"
            font.pixelSize: 12
        }
        RowLayout {
            Layout.fillWidth: true
            visible: card.status === "pending" && card.canDecide
            Item { Layout.fillWidth: true }
            Tool {
                text: "Deny"
                framed: true
                onClicked: card.decide(false)
            }
            Tool {
                text: "Approve & apply"
                enabled: card.deletions === 0 || confirmDelete.checked
                primary: true
                onClicked: card.decide(true)
            }
        }
    }
}
