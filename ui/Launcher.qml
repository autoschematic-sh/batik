import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ScrollView {
    id: launcher
    required property var recent
    signal pickRequested(bool create)
    signal recentRequested(string path)
    implicitHeight: 0
    contentWidth: availableWidth
    contentHeight: projects.y + projects.implicitHeight + 16
    ColumnLayout {
        id: projects
        width: Math.min(440, launcher.availableWidth - 48)
        x: (launcher.availableWidth - width) / 2
        y: Math.max(28, (launcher.availableHeight - implicitHeight) / 3)
        spacing: 4
        Text {
            text: "Batik"
            color: Theme.ink
            font.family: Theme.sans
            font.pixelSize: 28
            font.weight: Font.DemiBold
            Layout.bottomMargin: 14
        }
        RowLayout {
            spacing: 8
            Tool {
                text: "Open project…"
                framed: true
                onClicked: launcher.pickRequested(false)
            }
            Tool {
                text: "New project…"
                onClicked: launcher.pickRequested(true)
            }
        }
        Label {
            visible: launcher.recent.length > 0
            Layout.topMargin: 18
            Layout.bottomMargin: 4
            text: "Recent projects"
            font.weight: Font.DemiBold
            color: Theme.secondary
        }
        Repeater {
            model: launcher.recent
            ItemDelegate {
                id: row
                required property string modelData
                Layout.fillWidth: true
                implicitHeight: 35
                leftPadding: 6
                rightPadding: 6
                topPadding: 0
                bottomPadding: 0
                Accessible.name: modelData
                onClicked: launcher.recentRequested(modelData)
                background: Rectangle {
                    color: row.hovered || row.visualFocus ? Theme.hover : "transparent"
                }
                contentItem: RowLayout {
                    spacing: 10
                    Glyph {
                        shape: "folder"
                    }
                    Text {
                        text: row.modelData.split("/").pop()
                        textFormat: Text.PlainText
                        color: Theme.ink
                        font.family: Theme.sans
                        font.pixelSize: 13
                    }
                    Text {
                        text: row.modelData
                        textFormat: Text.PlainText
                        color: Theme.muted
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        horizontalAlignment: Text.AlignRight
                        font.family: Theme.mono
                        font.pixelSize: 10
                    }
                }
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: modelData
            }
        }
    }
}
