import QtQuick
import QtQuick.Controls.Basic

Button {
    id: control
    property string glyph: ""
    property string hint: ""
    property bool framed: false
    property bool active: false
    property bool primary: false
    implicitWidth: Math.max(28, contentItem.implicitWidth + (text ? 20 : 10))
    implicitHeight: 29
    leftPadding: text ? 10 : 5
    rightPadding: leftPadding
    hoverEnabled: true
    font.family: Theme.sans
    font.pixelSize: 12
    Accessible.name: text || hint
    ToolTip.text: hint
    ToolTip.visible: hovered && hint.length > 0
    ToolTip.delay: 650
    background: Rectangle {
        radius: 2
        color: control.primary ? (control.hovered ? "#d0e1ca" : Theme.accent) : control.active ? Theme.selected : control.hovered ? Theme.hover : "transparent"
        border.width: control.visualFocus || control.framed ? 1 : 0
        border.color: control.visualFocus ? Theme.accent : Theme.line
    }
    contentItem: Row {
        spacing: control.glyph && control.text ? 7 : 0
        Glyph {
            visible: control.glyph.length > 0
            anchors.verticalCenter: parent.verticalCenter
            width: 15
            height: 15
            shape: control.glyph
            ink: control.primary ? Theme.paper : Theme.secondary
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: control.text
            font: control.font
            color: control.primary ? Theme.paper : control.active ? Theme.accent : Theme.ink
        }
    }
    opacity: enabled ? 1 : 0.48
}
