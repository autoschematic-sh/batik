import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: review
    required property var snapshot
    spacing: 0
    readonly property var diff: snapshot?.comparison ?? null
    readonly property var localLines: (snapshot?.local ?? "").split("\n")
    readonly property var remoteLines: (snapshot?.content ?? "").split("\n")
    readonly property var changes: diff?.changes ?? []
    property real splitFraction: 0.5
    readonly property int leftWidth: Math.round(width * splitFraction)
    property int changeIndex: 0
    function jump(i) {
        if (!changes.length) return
        changeIndex = (i + changes.length) % changes.length
        list.positionViewAtIndex(changes[changeIndex], ListView.Center)
    }
    function firstChange() { changeIndex = 0; Qt.callLater(() => jump(0)) }
    onSnapshotChanged: { leftBar.position = 0; rightBar.position = 0; firstChange() }
    onVisibleChanged: { if (visible) firstChange() }
    function segment(row) {
        if (!diff?.segments.length)
            return {row: 0, local: 0, remote: 0, localLen: 0, remoteLen: 0, changed: false}
        let lo = 0, hi = diff.segments.length - 1
        while (lo < hi) {
            const mid = Math.ceil((lo + hi) / 2)
            if (diff.segments[mid].row <= row) lo = mid
            else hi = mid - 1
        }
        return diff.segments[lo]
    }
    function widthFor(lines) {
        let longest = 0
        for (const s of lines) longest = Math.max(longest, s.length + (s.split("\t").length-1)*3)
        return Math.ceil(longest * fontMetrics.advanceWidth("M")) + 30
    }
    function emphasized(source, other, left) {
        // Highlight the changed span inside a replaced pair. Iterate code points
        // so supplementary characters survive at both ends of the span.
        const a = Array.from(source), b = Array.from(other)
        let start = 0, tail = 0
        while (start < a.length && start < b.length && a[start] === b[start]) ++start
        while (tail < a.length - start && tail < b.length - start &&
               a[a.length - 1 - tail] === b[b.length - 1 - tail]) ++tail
        function html(part) {
            return part.join("").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
        }
        const end = a.length - tail
        return "<span style='white-space:pre'>" + html(a.slice(0, start)) + "<span style='background-color:" +
            (left ? Theme.removedWord : Theme.addedWord) + "'>" + html(a.slice(start, end)) + "</span>" + html(a.slice(end)) + "</span>"
    }
    FontMetrics { id: fontMetrics; font.family: Theme.mono; font.pixelSize: 12 }
    readonly property real localWidth: widthFor(localLines)
    readonly property real remoteWidth: widthFor(remoteLines)
    Shortcut { sequence: "F7"; enabled: review.visible && review.changes.length > 0; onActivated: review.jump(review.changeIndex + 1) }
    Shortcut { sequence: "Shift+F7"; enabled: review.visible && review.changes.length > 0; onActivated: review.jump(review.changeIndex - 1) }
    RowLayout {
        Layout.fillWidth: true
        Layout.preferredHeight: 34
        Layout.leftMargin: 12
        Layout.rightMargin: 8
        spacing: 8
        Label {
            Layout.fillWidth: true
            text: !review.diff ? "" : review.snapshot?.missing ? "Connector returned no remote definition" : !review.changes.length ? "Local and remote match." :
                "Working tree   +" + review.diff.added + "   −" + review.diff.removed
            color: Theme.secondary
            font.pixelSize: 12
        }
        Label {
            visible: review.changes.length > 0
            text: (review.changeIndex + 1) + " of " + review.changes.length
            color: Theme.muted
            font.pixelSize: 11
        }
        Tool { text: "Previous"; hint: "Previous change (Shift+F7)"; visible: review.changes.length > 1; onClicked: review.jump(review.changeIndex - 1) }
        Tool { text: "Next"; hint: "Next change (F7)"; visible: review.changes.length > 1; onClicked: review.jump(review.changeIndex + 1) }
    }
    Row {
        Layout.fillWidth: true
        Repeater {
            model: [review.snapshot?.missing ? "Remote · no definition" : "Remote · " + (review.snapshot?.connector ?? ""), "Local · working tree"]
            Rectangle {
                required property string modelData
                required property int index
                width: index === 0 ? review.leftWidth : review.width - review.leftWidth
                height: 27
                color: Theme.bar
                Text {
                    anchors.left: parent.left; anchors.leftMargin: 12; anchors.verticalCenter: parent.verticalCenter
                    text: modelData; color: Theme.secondary; font.family: Theme.sans; font.pixelSize: 12
                }
            }
        }
    }
    Item {
        Layout.fillWidth: true
        Layout.fillHeight: true
        ListView {
            id: list
            anchors.fill: parent
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: review.diff?.rows ?? 0
            ScrollBar.vertical: ScrollBar {}
            delegate: Row {
                id: pair
                required property int index
                readonly property var span: review.segment(index)
                readonly property int offset: index - span.row
                width: list.width
                height: 20
                Repeater {
                    model: 2
                    Rectangle {
                        id: side
                        required property int index
                        readonly property bool leftSide: index === 0
                        readonly property bool present: pair.offset < (leftSide ? pair.span.remoteLen : pair.span.localLen)
                        readonly property int line: (leftSide ? pair.span.remote : pair.span.local) + pair.offset
                        width: leftSide ? review.leftWidth : pair.width - review.leftWidth
                        height: pair.height
                        color: !pair.span.changed ? Theme.paper : !present ? Theme.sidebar : leftSide ? Theme.deletion : Theme.addition
                        Text {
                            width: 35; anchors.verticalCenter: parent.verticalCenter
                            text: side.present ? side.line + 1 : ""; horizontalAlignment: Text.AlignRight
                            color: Theme.muted; font.family: Theme.mono; font.pixelSize: 11
                        }
                        Text {
                            x: 40; anchors.verticalCenter: parent.verticalCenter
                            text: pair.span.changed && side.present ? (side.leftSide ? "−" : "+") : ""
                            color: side.leftSide ? Theme.removed : Theme.added; font.family: Theme.mono
                        }
                        Item {
                            x: 56; width: Math.max(0, parent.width - x - 3); height: parent.height; clip: true
                            TextEdit {
                                x: -(side.leftSide ? leftBar.position * Math.max(review.remoteWidth, parent.width) : rightBar.position * Math.max(review.localWidth, parent.width))
                                anchors.verticalCenter: parent.verticalCenter
                                readonly property bool paired: pair.span.changed && pair.offset < pair.span.localLen && pair.offset < pair.span.remoteLen
                                readOnly: true; selectByMouse: true; textFormat: paired ? TextEdit.RichText : TextEdit.PlainText
                                font.family: Theme.mono; font.pixelSize: 12; color: Theme.ink
                                text: {
                                    if (!side.present) return ""
                                    const lines = side.leftSide ? review.remoteLines : review.localLines
                                    const raw = lines[side.line] ?? ""
                                    let line = raw.replace(/\r$/, "").replace(/\t/g, "    ")
                                    if (pair.span.changed && raw.endsWith("\r")) line += "  ⟨CRLF⟩"
                                    if (pair.span.changed && side.line === lines.length - 1)
                                        line += "  ⟨no final newline⟩"
                                    if (paired) {
                                        const other = side.leftSide ? review.localLines[pair.span.local + pair.offset] : review.remoteLines[pair.span.remote + pair.offset]
                                        return review.emphasized(line, (other ?? "").replace(/\r$/, "").replace(/\t/g, "    "), side.leftSide)
                                    }
                                    return line
                                }
                            }
                        }
                    }
                }
            }
        }
        Rectangle {
            x: review.leftWidth; width: 1; height: parent.height
            color: divider.containsMouse || divider.pressed ? Theme.accent : Theme.line
            MouseArea {
                id: divider
                anchors.centerIn: parent; width: 8; height: parent.height
                hoverEnabled: true; cursorShape: Qt.SplitHCursor
                onPositionChanged: mouse => {
                    if (pressed && review.width > 0)
                        review.splitFraction = Math.max(0.2, Math.min(0.8, mapToItem(review, mouse.x, mouse.y).x / review.width))
                }
                onDoubleClicked: review.splitFraction = 0.5
            }
        }
    }
    Row {
        Layout.fillWidth: true
        ScrollBar { id: leftBar; orientation: Qt.Horizontal; width: review.leftWidth; size: Math.min(1, (width-59)/Math.max(1,review.remoteWidth)); active: size < 1 }
        ScrollBar { id: rightBar; orientation: Qt.Horizontal; width: review.width - review.leftWidth; size: Math.min(1, (width-59)/Math.max(1,review.localWidth)); active: size < 1 }
    }
}
