import QtQuick
import QtQuick.Controls.Basic

Rectangle {
    id: board
    required property var snapshot
    required property int selectedId
    signal chosen(int nodeId)
    color: Theme.sidebar
    radius: 5
    border.color: Theme.line
    readonly property int gap: width < 520 ? 24 : Math.min(144, width * 0.15 / Math.max(1, columns.length - 1))
    readonly property int inset: width < 520 ? 10 : 18
    readonly property int cardHeight: 46
    readonly property int rowHeight: cardHeight + 9
    readonly property var columns: {
        if (!snapshot || selectedId < 0) return []
        const node = snapshot.nodes[selectedId]
        function peers(ids, upstream) {
            const result = new Map()
            for (const linkId of ids) {
                const link = snapshot.links[linkId]
                const peer = upstream ? link.producer : link.consumer
                result.set(peer, !!result.get(peer) || link.declared)
            }
            return Array.from(result, ([id, declared]) => ({id, declared}))
        }
        const inputs = peers(node.inputs, true), uses = peers(node.consumers, false)
        const cols = []
        if (inputs.length) cols.push({label: "Reads from", peers: inputs})
        cols.push({label: "In focus", focused: true, peers: [{id: selectedId}]})
        if (uses.length) cols.push({label: "Used by", peers: uses})
        return cols
    }
    readonly property int maxRows: columns.reduce((n, col) => Math.max(n, Math.min(3, col.peers.length)), 1)
    readonly property real cardWidth: (width - 2 * inset - gap * (columns.length - 1)) / Math.max(1, columns.length)
    implicitHeight: 69 + maxRows * rowHeight
    function columnX(col) { return inset + col * (cardWidth + gap) }
    function cardY(col, row) { return 34 + (maxRows - Math.min(3, columns[col].peers.length)) * rowHeight / 2 + row * rowHeight }
    Canvas {
        id: wires
        anchors.fill: parent
        onPaint: {
            const c = getContext("2d")
            c.reset()
            c.fillStyle = Theme.line
            for (let x = 9; x < width - 5; x += 15)
                for (let y = 30; y < height - 25; y += 15)
                    c.fillRect(x, y, 1, 1)
            const center = board.columns.findIndex(col => col.focused)
            if (center < 0) return
            const midY = board.cardY(center, 0) + board.cardHeight / 2
            for (let col = 0; col < board.columns.length; ++col) {
                if (col === center) continue
                const upstream = col < center
                const start = board.columnX(upstream ? col : center) + board.cardWidth
                const end = start + board.gap
                const bend = (start + end) / 2
                const peers = board.columns[col].peers
                for (let row = 0; row < Math.min(3, peers.length); ++row) {
                    const peerY = board.cardY(col, row) + board.cardHeight / 2
                    const a = upstream ? peerY : midY, b = upstream ? midY : peerY
                    c.strokeStyle = peers[row].declared ? Theme.accent : Theme.link
                    c.lineWidth = 1.4
                    c.setLineDash(peers[row].declared ? [] : [3, 3])
                    c.beginPath(); c.moveTo(start, a); c.bezierCurveTo(bend, a, bend, b, end, b); c.stroke()
                    c.setLineDash([])
                    c.beginPath(); c.moveTo(end - 5, b - 3); c.lineTo(end - 1, b); c.lineTo(end - 5, b + 3); c.stroke()
                }
            }
        }
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
    }
    onColumnsChanged: wires.requestPaint()
    Repeater {
        model: board.columns
        delegate: Item {
            id: column
            required property var modelData
            required property int index
            x: board.columnX(index)
            width: board.cardWidth
            height: board.height
            Label {
                x: 2; y: 10; width: parent.width - 4
                text: column.modelData.label + (column.modelData.peers.length > 3 ? " · 3 of " + column.modelData.peers.length : "")
                elide: Text.ElideRight; color: Theme.secondary; font.pixelSize: 11
            }
            Repeater {
                model: column.modelData.peers.slice(0, 3)
                delegate: ItemDelegate {
                    id: card
                    required property var modelData
                    required property int index
                    readonly property var node: board.snapshot.nodes[modelData.id]
                    readonly property bool picked: !!column.modelData.focused
                    y: board.cardY(column.index, index)
                    width: column.width; height: board.cardHeight
                    padding: 8
                    activeFocusOnTab: !picked
                    hoverEnabled: true
                    Accessible.name: column.modelData.label + " " + node.path
                    onClicked: if (!picked) board.chosen(modelData.id)
                    background: Rectangle {
                        color: card.picked ? Theme.selected : card.hovered ? Theme.hover : Theme.paper
                        radius: 4
                        border.color: card.picked || card.visualFocus ? Theme.accent : Theme.low
                    }
                    contentItem: Column {
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2
                        Text {
                            width: parent.width; text: card.node.path.split("/").pop()
                            textFormat: Text.PlainText; color: Theme.ink
                            font.pixelSize: 13; font.weight: Font.DemiBold; elide: Text.ElideMiddle
                        }
                        Text {
                            width: parent.width; text: card.node.prefix
                            textFormat: Text.PlainText; color: card.picked ? Theme.accent : Theme.muted
                            font.family: Theme.mono; font.pixelSize: 10; elide: Text.ElideMiddle
                        }
                    }
                    ToolTip.visible: hovered
                    ToolTip.delay: 500
                    ToolTip.text: node.path
                }
            }
        }
    }
    Row {
        anchors { left: parent.left; leftMargin: board.inset; bottom: parent.bottom; bottomMargin: 9 }
        spacing: 16
        Label { text: "━━  Declared reference"; font.pixelSize: 11; color: Theme.accent }
        Label { text: "┄┄  Exact value match"; font.pixelSize: 11; color: Theme.link }
    }
}
