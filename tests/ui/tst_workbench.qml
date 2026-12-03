import QtQuick
import QtQuick.Controls.Basic
import QtTest
import "../../ui" as Batik

Item {
    id: host
    width: 620
    height: 450
    Component {
        id: builder
        Batik.PrefixBuilder {
            width: 250; height: 430
            prefixes: ({"infra": ["aws/s3","local"]})
        }
    }
    Component {
        id: manager
        Batik.ManageConnectors {
            width: 600; height: 430
            prefixes: ({"infra": ["aws/s3","local"]})
            catalogue: ["aws/s3","bundle-jinja"]
            installations: ({"infra": {"aws/s3": {installed:false,installable:true}, local:{installed:true,installable:false}}})
            installing: false
        }
    }
    Component {
        id: splitView
        SplitView {
            width: 400; height: 200
            handle: Batik.ResizeHandle { objectName: "divider" }
            Rectangle { objectName: "leftPanel"; SplitView.preferredWidth: 120; SplitView.minimumWidth: 60 }
            Rectangle { SplitView.fillWidth: true }
        }
    }
    Component {
        id: tree
        Batik.Explorer {
            width: 260; height: 300; remote: false; prefixes: ({infra: []}); selectedPath: ""
            actionsForRow: () => []
            filesystem: ({
                children: path => JSON.stringify({data: path === "" ? [
                    {name:"infra",path:"infra",directory:true}, {name:"README.md",path:"README.md",directory:false}
                ] : [{name:"a.ron",path:"infra/a.ron",directory:false},{name:"b.ron",path:"infra/b.ron",directory:false}]}),
                onlyFolder: path => ""
            })
        }
    }
    Component {
        id: strip
        Batik.EditorTabs {
            width: 600; selected: 0
            tabs: ListModel {
                ListElement { view: "Local"; path: "infra/a.ron"; pinned: true }
                ListElement { view: "Diff"; path: "infra/a.ron"; pinned: false }
            }
        }
    }
    SignalSpy { id: spy }
    TestCase {
        name: "Workbench"
        when: windowShown
        function find(item, text) {
            if (item.text === text) return item
            for (const child of item.children) {
                const found = find(child,text)
                if (found) return found
            }
            return null
        }
        function test_manager_missing_package_and_catalogue_selection() {
            const b = createTemporaryObject(manager, host)
            compare(b.prefix,"infra")
            compare(b.available,["bundle-jinja"])
            verify(find(b,"Missing").visible)
            verify(find(b,"Available").visible)
            spy.target = b; spy.signalName = "install"; spy.clear()
            mouseClick(find(b,"Install project connectors"))
            compare(spy.count,1)
            spy.signalName = "change"; spy.clear()
            b.contentItem.contentY = Math.max(0,b.contentItem.contentHeight - b.height)
            wait(0)
            mouseClick(find(b,"Add connector"))
            compare(spy.count,1)
            compare(Array.from(spy.signalArguments[0]),["addConnector","infra","bundle-jinja"])
        }
        function test_builder_opens_management_in_the_main_pane() {
            const b = createTemporaryObject(builder,host)
            spy.target = b; spy.signalName = "manage"; spy.clear()
            mouseClick(find(b,"Manage Connectors"))
            compare(spy.count,1)
            compare(Array.from(spy.signalArguments[0]),["infra"])
            verify(!find(b,"Install project connectors"))
            verify(!find(b,"Add connector"))
        }
        function test_theme_changes_and_unknown_theme_fallback() {
            const original = Batik.Theme.name
            Batik.Theme.name = "Solarized Dark"
            compare(Batik.Theme.paper.toString(),"#002b36")
            Batik.Theme.name = "Solarized Light"
            compare(Batik.Theme.paper.toString(),"#fdf6e3")
            Batik.Theme.name = "unknown"
            compare(Batik.Theme.paper.toString(),"#191c1e")
            Batik.Theme.name = original
        }
        function test_same_file_has_distinct_selectable_views() {
            const t = createTemporaryObject(strip,host)
            const diff = find(t,"a.ron · Diff")
            verify(diff)
            spy.target = t; spy.signalName = "activated"; spy.clear()
            mouseClick(diff)
            tryCompare(spy,"count",1)
            compare(Array.from(spy.signalArguments[0]),[1])
        }
        function test_expanding_and_refreshing_the_tree_keep_existing_rows_alive() {
            const t = createTemporaryObject(tree,host)
            t.rebuild()
            const list = findChild(t,"fileTree")
            compare(list.count,2)
            wait(0)
            const folder = list.itemAtIndex(0)
            verify(folder)
            mouseClick(folder)
            compare(list.count,4)
            compare(list.itemAtIndex(0),folder)
            t.refreshFiles()
            compare(list.itemAtIndex(0),folder)
            mouseClick(folder)
            compare(list.count,2)
            compare(list.itemAtIndex(0),folder)
        }
        function test_both_edges_of_the_wider_divider_resize_the_sidebar() {
            const split = createTemporaryObject(splitView,host)
            wait(0)
            const divider = findChild(split,"divider")
            const left = findChild(split,"leftPanel")
            compare(divider.width,10)
            const original = left.width
            let point = divider.mapToItem(split,1,50)
            mousePress(split,point.x,point.y)
            mouseMove(split,point.x + 30,point.y,20)
            mouseRelease(split,point.x + 30,point.y)
            tryCompare(left,"width",original + 30)
            point = divider.mapToItem(split,8,50)
            mousePress(split,point.x,point.y)
            mouseMove(split,point.x - 20,point.y,20)
            mouseRelease(split,point.x - 20,point.y)
            tryCompare(left,"width",original + 10)
        }
    }
}
