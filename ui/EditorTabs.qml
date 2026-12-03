import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: strip
    required property var tabs
    required property int selected
    signal activated(int i)
    signal closed(int i)
    signal pinned(int i)
    signal alternate(int i)
    implicitHeight: 38
    color: Theme.bar
    ListView {
        id: list
        anchors.fill: parent
        clip: true
        orientation: ListView.Horizontal
        model: strip.tabs
        currentIndex: strip.selected
        onCurrentIndexChanged: if (currentIndex >= 0) positionViewAtIndex(currentIndex, ListView.Contain)
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.horizontal: ScrollBar { height: 3 }
        delegate: Rectangle {
            id: tab
            required property int index
            required property string path
            required property string view
            required property bool pinned
            readonly property bool active: index === strip.selected
            readonly property string label: (view === "Map" ? "Resource map" : view === "Connectors" ? "Manage Connectors" : path.split("/").pop())
                + (view === "Diff" ? " · Diff" : view === "Remote" ? " · Remote" : "")
            width: Math.min(228, Math.max(100, caption.implicitWidth + 66))
            height: list.height
            color: active ? Theme.paper : hover.hovered ? Theme.hover : Theme.bar
            HoverHandler { id: hover }
            TapHandler { onTapped: strip.activated(tab.index); onDoubleTapped: strip.pinned(tab.index) }
            TapHandler { acceptedButtons: Qt.RightButton; onTapped: menu.popup() }
            WorkbenchMenu {
                id: menu
                Action { text: tab.pinned ? "Unpin tab" : "Pin tab"; onTriggered: strip.pinned(tab.index) }
                Action { text: "Close tab"; onTriggered: strip.closed(tab.index) }
                Action {
                    text: tab.view === "Diff" ? "Open remote snapshot" : "Open comparison"
                    enabled: tab.view === "Remote" || tab.view === "Diff"
                    onTriggered: strip.alternate(tab.index)
                }
            }
            Rectangle { anchors.top: parent.top; width: parent.width; height: 2; color: tab.active ? Theme.accent : "transparent" }
            Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: Theme.line }
            RowLayout {
                anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 4; spacing: 6
                Glyph {
                    shape: tab.view === "Connectors" ? "builder" : tab.view === "Map" ? "map" : tab.view === "Diff" ? "diff" : tab.view === "Remote" ? "cloud" : "file"
                    ink: tab.active ? Theme.accent : Theme.muted
                    Layout.preferredWidth: 14; Layout.preferredHeight: 14
                }
                Text {
                    id: caption; Layout.fillWidth: true
                    text: tab.label; textFormat: Text.PlainText; elide: Text.ElideMiddle
                    font.pixelSize: 12; color: tab.active ? Theme.ink : Theme.secondary
                }
                Tool {
                    implicitWidth: 23; implicitHeight: 24
                    glyph: tab.pinned ? "pin" : "close"
                    hint: tab.pinned ? "Unpin tab" : "Close tab"
                    onClicked: tab.pinned ? strip.pinned(tab.index) : strip.closed(tab.index)
                }
            }
            Accessible.role: Accessible.PageTab
            Accessible.name: label
            Accessible.onPressAction: strip.activated(index)
            ToolTip.visible: hover.hovered && !menu.visible
            ToolTip.delay: 800; ToolTip.text: path || label
        }
    }
}
