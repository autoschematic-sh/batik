import QtQuick
import QtQuick.Controls.Basic

Rectangle {
    id: handle
    property bool vertical: false
    implicitWidth: vertical ? 1 : 10
    implicitHeight: vertical ? 10 : 1
    color: Theme.sidebar
    Rectangle {
        anchors.centerIn: parent
        width: parent.vertical ? parent.width : 1
        height: parent.vertical ? 1 : parent.height
        color: handle.SplitHandle.hovered || handle.SplitHandle.pressed ? Theme.accent : Theme.line
    }
    HoverHandler { cursorShape: parent.vertical ? Qt.SplitVCursor : Qt.SplitHCursor }
}
