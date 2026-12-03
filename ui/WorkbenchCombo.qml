import QtQuick
import QtQuick.Controls.Basic

ComboBox {
    id: box
    delegate: ItemDelegate {
        required property var modelData
        required property int index
        width: box.width
        leftPadding: 12; rightPadding: 12; topPadding: 8; bottomPadding: 8
        text: box.textRole ? modelData[box.textRole] : modelData
        highlighted: box.highlightedIndex === index
    }
}
