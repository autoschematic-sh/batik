import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Item {
    id: doc
    property string source: ""
    property string syntax: ""
    readonly property bool styled: source.length <= 98304
    property int lineCount: source.length ? source.split("\n").length : 0
    readonly property real lineHeight: styled ? Math.ceil(metrics.lineSpacing + 3) : preview.cursorRectangle.height
    readonly property int topInset: 18
    property int highlightedLine: 0
    property bool finding: false
    property var matches: []
    property int matchIndex: -1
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
            const c = s.startsWith("+") ? Theme.accent : s.startsWith("-") ? Theme.warning : s.startsWith("@@") ? Theme.link : ""
            return c ? color(s, c) : escapeHtml(s)
        }
        if (syntax !== "yaml" && syntax !== "yml" && syntax !== "ron" && syntax !== "json")
            return escapeHtml(s)
        if (/^\s*(#|\/\/)/.test(s))
            return color(s, Theme.muted)
        const match = /^(\s*(?:-\s+)?)([\w.\/-]+|"(?:[^"\\]|\\.)*")(:)(.*)$/.exec(s)
        if (match)
            return escapeHtml(match[1]) + color(match[2], Theme.link) + ":" + escapeHtml(match[4])
        return escapeHtml(s)
    }
    function rewind() {
        view.contentX = 0
        view.contentY = 0
    }
    function clearLocation() {
        highlightedLine = 0
        finding = false
        search.clear()
        preview.deselect()
    }
    function goToLine(line) {
        highlightedLine = Math.min(doc.lineCount, Math.max(1, line))
        Qt.callLater(() => {
            if (!doc.visible || !doc.highlightedLine || doc.finding) return
            view.contentY = Math.max(0, Math.min(view.contentHeight - view.height,
                doc.topInset + (doc.highlightedLine - 1) * doc.lineHeight - view.height / 3))
            preview.forceActiveFocus()
        })
    }
    function findInFile() {
        const selected = preview.selectedText
        finding = true
        if (selected && !/[\r\n\u2028\u2029]/.test(selected)) search.text = selected
        search.forceActiveFocus()
        search.selectAll()
    }
    function closeFind() {
        finding = false
        preview.deselect()
        preview.forceActiveFocus()
    }
    function updateMatches() {
        if (!finding || !search.text.length) {
            matches = []
            matchIndex = -1
            preview.deselect()
            return
        }
        // Search the displayed plain text so Qt's rich-text paragraph positions,
        // CRLF normalization and UTF-16 selection offsets agree.
        const plain = preview.getText(0, preview.length)
        const escaped = search.text.replace(/[.*+?^{}$()|[\]\\]/g, "\\$&")
        const re = new RegExp(escaped, "gi")
        const found = []
        let match
        while ((match = re.exec(plain)) !== null) found.push(match.index)
        matches = found
        matchIndex = -1
        if (found.length) jumpMatch(1)
        else preview.deselect()
    }
    function jumpMatch(step) {
        if (!matches.length) return
        matchIndex = (matchIndex + step + matches.length) % matches.length
        const start = matches[matchIndex]
        preview.select(start, start + search.text.length)
        const rect = preview.positionToRectangle(start)
        if (rect.y + topInset < view.contentY || rect.y + rect.height + topInset > view.contentY + view.height)
            view.contentY = Math.max(0, Math.min(view.contentHeight - view.height, topInset + rect.y - view.height / 3))
        const end = preview.positionToRectangle(start + search.text.length)
        if (preview.x + rect.x < view.contentX || preview.x + end.x > view.contentX + view.width)
            view.contentX = Math.max(0, Math.min(view.contentWidth - view.width, preview.x + rect.x - 16))
    }
    onSourceChanged: {
        rewind()
        highlightedLine = 0
        if (finding) Qt.callLater(updateMatches)
    }
    onFindingChanged: if (finding) updateMatches()

    Rectangle {
        id: findBar
        anchors { top: parent.top; left: parent.left; right: parent.right }
        visible: doc.finding
        height: visible ? 40 : 0
        color: Theme.bar
        RowLayout {
            anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 7
            spacing: 5
            Glyph { shape: "search" }
            TextField {
                id: search
                Layout.fillWidth: true; implicitHeight: 27
                Accessible.name: "Find in file"; placeholderText: "Find in file…"; selectByMouse: true
                color: Theme.ink; placeholderTextColor: Theme.muted
                background: Rectangle { radius: 2; color: Theme.paper; border.color: search.activeFocus ? Theme.accent : Theme.line }
                onTextChanged: doc.updateMatches()
                Keys.onReturnPressed: event => doc.jumpMatch((event.modifiers & Qt.ShiftModifier) ? -1 : 1)
                Keys.onEnterPressed: event => doc.jumpMatch((event.modifiers & Qt.ShiftModifier) ? -1 : 1)
                Keys.onEscapePressed: doc.closeFind()
            }
            Label {
                text: !search.text ? "" : doc.matches.length ? (doc.matchIndex + 1) + " of " + doc.matches.length : "No matches"
                color: Theme.secondary; font.pixelSize: 11
            }
            Tool { glyph: "back"; hint: "Previous match (Shift+Enter)"; enabled: doc.matches.length > 0; onClicked: doc.jumpMatch(-1) }
            Tool { glyph: "right"; hint: "Next match (Enter)"; enabled: doc.matches.length > 0; onClicked: doc.jumpMatch(1) }
            Tool { glyph: "close"; hint: "Close find"; onClicked: doc.closeFind() }
        }
    }

    Rectangle {
        id: gutter
        anchors {
            top: findBar.bottom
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
                readonly property int first: Math.max(0, Math.floor((view.contentY - doc.topInset) / doc.lineHeight))
                readonly property int number: index + first + 1
                visible: number <= Math.max(1, doc.lineCount)
                x: 0
                width: gutter.width - 12
                y: doc.topInset + (number - 1) * doc.lineHeight - view.contentY
                height: doc.lineHeight
                horizontalAlignment: Text.AlignRight
                verticalAlignment: Text.AlignVCenter
                text: number
                color: number === doc.highlightedLine ? Theme.accent : Theme.muted
                font.family: Theme.mono
                font.pixelSize: 12
            }
        }
    }
    Flickable {
        id: view
        anchors {
            top: findBar.bottom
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
        Rectangle {
            visible: doc.highlightedLine > 0
            x: view.contentX
            y: doc.topInset + (doc.highlightedLine - 1) * doc.lineHeight
            width: view.width; height: doc.lineHeight; color: Theme.selected
            Rectangle { width: 2; height: parent.height; color: Theme.accent }
        }
        TextEdit {
            id: preview
            Accessible.name: "File contents"
            x: 4
            y: doc.topInset
            readOnly: true
            selectByMouse: true
            selectByKeyboard: true
            persistentSelection: doc.finding
            activeFocusOnTab: true
            textFormat: doc.styled ? TextEdit.RichText : TextEdit.PlainText
            // One preformatted block per line gives the text and gutter identical leading.
            text: {
                if (!doc.styled)
                    return doc.source
                const style = "white-space:pre;margin:0;line-height:" + doc.lineHeight + "px"
                return doc.source.split("\n").map(raw => {
                    const line = raw.replace(/\r$/, "")
                    return line.length ? "<p style='" + style + "'>" + doc.highlight(line) + "</p>"
                                       : "<p style='-qt-paragraph-type:empty;" + style + "'><br/></p>"
                }).join("")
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
