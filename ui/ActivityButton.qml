import QtQuick
import QtQuick.Controls.Basic

AbstractButton {
    id: button
    required property string glyph
    property bool selected: false
    implicitWidth: 48; implicitHeight: 46
    hoverEnabled: true
    Accessible.name: text
    ToolTip.visible: hovered
    ToolTip.delay: 450
    ToolTip.text: text
    background: Rectangle {
        color: button.hovered || button.selected ? Theme.sidebar : "transparent"
        Rectangle {
            width: 2; height: 24; anchors.verticalCenter: parent.verticalCenter
            visible: button.selected || button.visualFocus; color: Theme.accent
        }
    }
    contentItem: Item {
        Glyph {
            anchors.centerIn: parent; width: 21; height: 21
            shape: button.glyph; ink: button.selected ? Theme.accent : button.hovered ? Theme.ink : Theme.muted
        }
    }
}
