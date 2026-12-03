import QtQuick
import QtTest
import "../../ui" as Batik

Item {
    id: surface
    width: 640
    height: 360

    TestCase {
        id: test
        name: "Investigation"
        when: windowShown

        function named(item, name) {
            if (item.Accessible.name === name) return item
            for (const child of item.children) {
                const found = named(child, name)
                if (found) return found
            }
            return null
        }
        readonly property var graph: ({
            nodes: [
                {path: "net/shared.ron", prefix: "net", inputs: [], consumers: [0], notes: []},
                {path: "app/api.ron", prefix: "app", inputs: [0], consumers: [], notes: []},
                {path: "app/review.ron", prefix: "app", inputs: [], consumers: [], notes: [{field: "region"}]}
            ],
            links: [{producer: 0, consumer: 1, declared: false, recorded: true}],
            groups: [[0, 1]], isolated: [2]
        })
        Component { id: board; Batik.Neighborhood { width: surface.width; height: implicitHeight; snapshot: test.graph; selectedId: 0 } }
        Component { id: nav; Batik.MapNavigator { width: 220; height: 320; snapshot: test.graph; selectedId: 0 } }
        Component { id: document; Batik.Document { width: 600; height: 220; syntax: "ron" } }
        SignalSpy { id: chosen; signalName: "chosen" }

        function test_peer_is_drawn_downstream_and_opens_by_click() {
            const view = createTemporaryObject(board, surface)
            verify(view)
            const producer = named(view, "In focus net/shared.ron")
            const consumer = named(view, "Used by app/api.ron")
            verify(producer && consumer)
            verify(consumer.mapToItem(view, 0, 0).x > producer.mapToItem(view, producer.width, 0).x)
            chosen.target = view
            chosen.clear()
            mouseClick(consumer)
            compare(chosen.count, 1)
            compare(chosen.signalArguments[0][0], 1)
        }
        function test_filter_finds_files_outside_the_open_group() {
            const view = createTemporaryObject(nav, surface)
            verify(view)
            compare(view.reviewCount, 1)
            view.reviewOnly = true
            compare(view.rows.filter(r => !r.group).map(r => r.path), ["app/review.ron"])
            view.reviewOnly = false
            const filter = named(view, "Filter resource map")
            verify(filter)
            filter.text = "APP/API"
            filter.forceActiveFocus()
            chosen.target = view
            chosen.clear()
            keyClick(Qt.Key_Return)
            compare(chosen.count, 1)
            compare(chosen.signalArguments[0][0], 1)
        }
        function test_source_lines_and_literal_find_agree_with_the_display() {
            const text = "Obj(\r\n\r\n\r\n  id: \"x[1].*\",\r\n  other: \"X[1].*\",\r\n)\r\n"
            const view = createTemporaryObject(document, surface, {source: text})
            verify(view)
            const contents = named(view, "File contents")
            verify(contents)
            const plain = contents.getText(0, contents.length)
            compare(plain.replace(/\u2029/g, "\n"), text.replace(/\r\n/g, "\n"))
            const line4 = contents.positionToRectangle(plain.indexOf("  id")).y
            const line1 = contents.positionToRectangle(0).y
            compare(line4 - line1, 3 * view.lineHeight)
            view.goToLine(4)
            wait(0)
            compare(view.highlightedLine, 4)
            view.findInFile()
            const search = named(view, "Find in file")
            search.text = "x[1].*"
            tryCompare(view, "matchIndex", 0)
            compare(contents.selectedText, "x[1].*")
            keyClick(Qt.Key_Return)
            compare(contents.selectedText, "X[1].*")
            keyClick(Qt.Key_Return, Qt.ShiftModifier)
            compare(view.matchIndex, 0)
            keyClick(Qt.Key_Escape)
            verify(!view.finding)
        }
        function test_large_plain_preview_keeps_the_source_line_in_view() {
            const filler = "  // unchanged resource properties\n".repeat(3200)
            const view = createTemporaryObject(document, surface, {source: filler + "Vpc()"})
            verify(!view.styled)
            const contents = named(view, "File contents")
            view.goToLine(3201)
            wait(0)
            const line = contents.positionToRectangle(filler.length)
            const visible = contents.mapToItem(view, 0, line.y)
            verify(visible.y >= 0 && visible.y + line.height <= view.height)
            verify(Math.abs(line.y - (view.highlightedLine - 1) * view.lineHeight) < view.lineHeight / 2)
        }
    }
}
