import QtQuick
import QtTest
import "../../ui" as Batik

Item {
    id: host
    width: 420
    height: 720

    Component {
        id: sidebar
        Batik.AgentPane { width: 350; height: 680 }
    }

    SignalSpy { id: actions; signalName: "action" }

    TestCase {
        name: "Agent"
        when: windowShown

        function byText(item, text) {
            if (item.text === text)
                return item
            for (const child of item.children) {
                const found = byText(child,text)
                if (found)
                    return found
            }
            return null
        }

        function chatState(entries, phase) {
            return {
                chats:[{id:7,title:"Infrastructure"}],
                selected:{id:7,title:"Infrastructure",provider:"open_ai",model:"test",entries:entries},
                providers:[{id:"open_ai",label:"OpenAI",models:["test"],ready:true}],
                running:phase ? 7 : null,
                phase:phase
            }
        }

        function test_plan_review_dispatches_the_displayed_plan_id() {
            const pane = createTemporaryObject(sidebar,host)
            actions.target = pane
            actions.clear()
            const plan = {
                id:42, status:"pending", message:"1 operation across 1 resource",
                rows:[{
                    path:"dev/example.ron",prefix:"dev",connector:"example",address:"example.ron",change:"Update",
                    diff:"--- Live\n+++ Proposed\n-2\n+3",
                    operations:[{friendly_message:"Change the setting",op_definition:"Set(value: 3)",writes_outputs:[]}]
                }]
            }
            pane.showConversation(chatState([{kind:"plan",review:plan}],"review"))
            tryVerify(() => !!byText(pane,"Approve & apply"))
            verify(byText(pane,"Change the setting").visible)
            wait(0)
            mouseClick(byText(pane,"Details"))
            tryVerify(() => byText(pane,"Set(value: 3)").visible)
            verify(byText(pane,plan.rows[0].diff).visible)
            mouseClick(byText(pane,"Deny"))
            compare(actions.count,1)
            compare(actions.signalArguments[0][0].id,42)
            compare(actions.signalArguments[0][0].approve,false)
            mouseClick(byText(pane,"Approve & apply"))
            compare(actions.count,2)
            compare(actions.signalArguments[1][0].approve,true)

            plan.status = "expired"
            pane.showConversation(chatState([{kind:"plan",review:plan}],""))
            tryVerify(() => byText(pane,"Plan expired").visible)
            verify(!byText(pane,"Approve & apply").visible)
        }

        function test_deletions_need_confirmation_and_replan_uses_saved_paths() {
            const pane = createTemporaryObject(sidebar,host)
            actions.target = pane
            actions.clear()
            const plan = {
                id:11,status:"pending",message:"One deletion",
                rows:[{path:"dev/old.ron",change:"Delete",operations:[
                    {friendly_message:"Remove resource",op_definition:"Delete",writes_outputs:[]}
                ]}]
            }
            pane.showConversation(chatState([{kind:"plan",review:plan}],"review"))
            tryVerify(() => !!byText(pane,"Approve & apply"))
            verify(!byText(pane,"Approve & apply").enabled)
            wait(0)
            mouseClick(byText(pane,"Confirm live deletions (1)"))
            verify(byText(pane,"Approve & apply").enabled)
            plan.status = "failed"
            plan.rows[0].outcome = {state:"stopped",completed:0}
            pane.showConversation(chatState([{kind:"plan",review:plan}],""))
            tryVerify(() => byText(pane,"Plan again")?.visible)
            verify(byText(pane,"Stopped · 0 of 1 operations completed").visible)
            mouseClick(byText(pane,"Plan again"))
            compare(actions.count,1)
            compare(actions.signalArguments[0][0].action,"plan")
            compare(actions.signalArguments[0][0].paths,["dev/old.ron"])
        }

        function test_drafts_and_edit_access_stay_with_the_conversation() {
            const pane = createTemporaryObject(sidebar,host)
            actions.target = pane
            actions.clear()
            const first = chatState([],"")
            first.chats.push({id:8,title:"Other"})
            const other = chatState([],"")
            other.chats = first.chats
            other.selected.id = 8
            pane.showConversation(first)
            const input = findChild(pane,"agentComposer")
            input.text = "Draft for project review"
            const edits = findChild(pane,"agentLocalEdits")
            verify(!edits.checked)
            wait(0)
            mouseClick(edits)
            compare(actions.signalArguments[0][0].action,"local_edits")
            compare(actions.signalArguments[0][0].enabled,true)
            first.selected.allow_edits = true
            pane.showConversation(other)
            compare(input.text,"")
            verify(!edits.checked)
            pane.showConversation(first)
            compare(input.text,"Draft for project review")
            verify(edits.checked)
            pane.reset()
            pane.showConversation(first)
            compare(input.text,"")
        }

        function test_stream_and_history_search_are_routed_to_the_correct_conversation() {
            const pane = createTemporaryObject(sidebar,host)
            actions.target = pane
            actions.clear()
            pane.showConversation(chatState([{kind:"user",text:"Hello"}],"thinking"))
            pane.appendDelta(8,"someone else's response")
            compare(findChild(pane,"agentStream").text,"")
            pane.appendDelta(7,"First ")
            pane.appendDelta(7,"part")
            compare(findChild(pane,"agentStream").text,"First part")
            wait(0)
            mouseClick(byText(pane,"Search"))
            findChild(pane,"agentSearch").text = "terraform"
            tryCompare(actions,"count",1)
            compare(actions.signalArguments[0][0].query,"terraform")
        }

        function test_settings_support_connection_and_budget_from_the_sidebar() {
            const pane = createTemporaryObject(sidebar,host)
            actions.target = pane
            actions.clear()
            pane.showConversation(chatState([],""))
            wait(0)
            mouseClick(byText(pane,"Settings"))
            const dialog = findChild(pane,"agentSettings")
            verify(dialog)
            tryVerify(() => dialog.opened)
            const connect = byText(dialog.contentItem,"Continue with ChatGPT")
            verify(connect.visible)
            verify(waitForRendering(connect))
            mouseClick(connect)
            compare(actions.count,1)
            compare(actions.signalArguments[0][0].command.operation,"sign_in")
            const secret = findChild(dialog.contentItem,"agentApiKey")
            secret.text = "fixture-key"
            mouseClick(byText(dialog.contentItem,"Save connection"))
            compare(actions.signalArguments[1][0].command.key,"fixture-key")
            compare(secret.text,"")
            mouseClick(byText(dialog.contentItem,"Usage & limits"))
            wait(0)
            findChild(dialog.contentItem,"agentBudget").text = "2.50"
            mouseClick(byText(dialog.contentItem,"Save budget"))
            compare(actions.signalArguments[2][0].action,"budget")
            compare(actions.signalArguments[2][0].limit,2.5)
            dialog.close()
        }

        function test_composer_submits_to_the_selected_conversation() {
            const pane = createTemporaryObject(sidebar,host)
            actions.target = pane
            actions.clear()
            pane.showConversation(chatState([],""))
            const input = findChild(pane,"agentComposer")
            input.text = "Check the current working tree"
            wait(0)
            mouseClick(byText(pane,"Send"))
            compare(actions.count,1)
            compare(actions.signalArguments[0][0].action,"send")
            compare(actions.signalArguments[0][0].text,input.text)
        }
    }
}
