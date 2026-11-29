import QtQuick
import QtQuick.Controls.Basic

Item {
    id: doc
    property string source: ""
    property string syntax: ""
    readonly property bool styled: source.length <= 98304
    property int lineCount: source.length ? source.split("\n").length : 0
    readonly property real lineHeight: styled ? Math.ceil(metrics.lineSpacing + 3) : preview.cursorRectangle.height
    readonly property int topInset: 18
    FontMetrics {
        id: metrics
        font.family: Theme.mono
        font.pixelSize: 13
    }
    function escapeHtml(s) {
        return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    }
    function highlight(s) {
        function color(text, c) {
            return "<span style='color:" + c + "'>" + escapeHtml(text) + "</span>"
        }
        if (syntax === "diff") {
            const c = s.startsWith("+") ? "#a9cfab" : s.startsWith("-") ? "#dfa797" : s.startsWith("@@") ? "#8fb9cb" : ""
            return c ? color(s, c) : escapeHtml(s)
        }
        if (syntax !== "yaml" && syntax !== "yml" && syntax !== "ron" && syntax !== "json")
            return escapeHtml(s)
        if (/^\s*(#|\/\/)/.test(s))
            return color(s, "#89958e")
        const match = /^(\s*(?:-\s+)?)([\w.\/-]+|"(?:[^"\\]|\\.)*")(:)(.*)$/.exec(s)
        if (match)
            return escapeHtml(match[1]) + color(match[2], "#a9c5cc") + ":" + escapeHtml(match[4])
        return escapeHtml(s)
    }
    function rewind() {
        view.contentX = 0
        view.contentY = 0
    }
    onSourceChanged: rewind()

    Rectangle {
        id: gutter
        anchors {
            top: parent.top
            bottom: parent.bottom
            left: parent.left
        }
        width: Math.max(50, 22 + String(Math.max(1, doc.lineCount)).length * 8)
        color: Theme.paper
        clip: true
        Repeater {
            model: Math.ceil(gutter.height / doc.lineHeight) + 2
            Text {
                required property int index
                readonly property int first: Math.floor(view.contentY / doc.lineHeight)
                readonly property int number: index + first + 1
                visible: number <= Math.max(1, doc.lineCount)
                x: 0
                width: gutter.width - 12
                y: doc.topInset + (number - 1) * doc.lineHeight - view.contentY
                height: doc.lineHeight
                horizontalAlignment: Text.AlignRight
                verticalAlignment: Text.AlignVCenter
                text: number
                color: Theme.low
                font.family: Theme.mono
                font.pixelSize: 12
            }
        }
    }
    Flickable {
        id: view
        anchors {
            top: parent.top
            bottom: parent.bottom
            right: parent.right
            left: gutter.right
        }
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        contentWidth: Math.max(width, preview.contentWidth + 32)
        contentHeight: Math.max(height, doc.topInset * 2 + preview.height)
        ScrollBar.horizontal: ScrollBar {}
        ScrollBar.vertical: ScrollBar {}
        TextEdit {
            id: preview
            x: 4
            y: doc.topInset
            readOnly: true
            selectByMouse: true
            selectByKeyboard: true
            activeFocusOnTab: true
            textFormat: doc.styled ? TextEdit.RichText : TextEdit.PlainText
            // One preformatted block per line gives the text and gutter identical leading.
            text: {
                if (!doc.styled)
                    return doc.source
                return doc.source.split("\n").map(s => "<p style='white-space:pre;margin:0;line-height:" + doc.lineHeight + "px'>" + (doc.highlight(s) || "<br/>") + "</p>").join("")
            }
            color: Theme.ink
            selectionColor: Theme.selected
            selectedTextColor: Theme.ink
            font.family: Theme.mono
            font.pixelSize: 13
            wrapMode: TextEdit.NoWrap
        }
    }
}
