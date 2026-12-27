pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io
import "parts.js" as Parts

// The chat card. `toren-assistant` does all the work and saves everything.
Rectangle {
    id: chat
    signal closeRequested()

    readonly property string program: Quickshell.env("TOREN_ASSISTANT") || "toren-assistant"
    readonly property bool busy: asking.running
    property bool waiting: false      // asked, and nothing said yet
    property bool looking: false      // the AI asked to see the hardware
    property string chatId: ""
    property var ais: []
    property var ai: ais.find(a => a.id === saved.ai) || ais.find(Parts.answers) || ais[0] || null
    property string tool: ""          // whose models the picker shows
    readonly property var tools: ais.map(a => a.tool).filter((t, i, all) => all.indexOf(t) === i)
    readonly property var offered: Parts.search(ais, find.text, tool)
    property var history: []
    property string view: "chat"      // chat, limits, history, ais, connect
    readonly property bool empty: messages.count === 0
    readonly property bool ready: ais.some(Parts.answers)   // there is an AI that can answer
    onViewChanged: {
        if (view === "history") chats.running = true;
        if (view === "ais") {
            chat.tool = chat.ai ? chat.ai.tool : "";
            find.clear();
            find.forceActiveFocus();
            var at = chat.offered.findIndex(a => a.id === chat.ai.id);
            Qt.callLater(() => aiList.positionViewAtIndex(Math.max(0, at), ListView.Center));
        }
    }
    function use(ai) { saved.ai = ai.id; chat.view = "chat"; input.forceActiveFocus(); }

    radius: 22
    color: Qt.alpha(Look.back, 0.97)
    border.color: Look.line
    clip: true

    ListModel { id: messages }

    function send(text) {
        text = text.trim();
        if (!text || chat.busy || !chat.ai) return;
        chat.view = "chat";
        messages.append({ role: "user", text: text, ai: "", stopped: false, looked: false });
        list.follow = true;
        asking.question = text;
        asking.stopped = false;
        asking.command = [chat.program, "ask", chat.ai.id].concat(chat.chatId ? [chat.chatId] : []);
        chat.waiting = true;
        chat.looking = false;
        asking.stdinEnabled = true;
        asking.running = true;
    }
    function stop() {
        if (!chat.busy) return;
        asking.stopped = true;
        asking.signal(15);
    }
    function fresh() {
        if (chat.busy) return;
        messages.clear();
        chat.chatId = "";
        chat.view = "chat";
        input.forceActiveFocus();
    }
    function open(id) {
        if (chat.busy) return;
        loading.command = [chat.program, "chat", id];
        loading.running = true;
    }
    function heard(line) {
        var v;
        try { v = JSON.parse(line); } catch (e) { return; }
        var last = messages.count - 1;
        if (v.type === "start") {
            chat.chatId = v.chat;
        } else if (v.type === "delta") {
            if (chat.waiting) {
                chat.waiting = false;
                messages.append({ role: "ai", text: v.text, ai: chat.ai.tool + " · " + chat.ai.name, stopped: false, looked: chat.looking });
            } else {
                messages.setProperty(last, "text", messages.get(last).text + v.text);
            }
        } else if (v.type === "hardware") {
            // what it said before was only that it will look
            if (!chat.waiting) messages.remove(last);
            chat.waiting = true;
            chat.looking = true;
        } else if (v.type === "error") {
            chat.waiting = false;
            messages.append({ role: "error", text: v.text, ai: "", stopped: false, looked: false });
        }
    }

    Process {
        id: asking
        property string question: ""
        property bool stopped: false
        onStarted: { write(question); stdinEnabled = false; }
        stdout: SplitParser { onRead: line => chat.heard(line) }
        onExited: code => {
            var last = messages.count - 1;
            if (stopped && last >= 0 && messages.get(last).role === "ai")
                messages.setProperty(last, "stopped", true);
            else if (chat.waiting)
                messages.append({ role: "error", text: stopped ? "Stopped." : "No answer came. Try again.", ai: "", stopped: false, looked: false });
            chat.waiting = false;
            input.forceActiveFocus();
        }
    }
    Process {
        id: loading
        stdout: StdioCollector {
            onStreamFinished: {
                var v;
                try { v = JSON.parse(text); } catch (e) { return; }
                if (v.type !== "chat" || chat.busy) return;
                messages.clear();
                for (var m of v.messages)
                    messages.append({ role: m.role, text: m.text, ai: m.ai || "", stopped: m.stopped === true, looked: m.looked === true });
                chat.chatId = v.id;
                chat.view = "chat";
                list.follow = true;
                input.forceActiveFocus();
            }
        }
    }
    Process {
        id: chats
        property bool first: true
        running: true
        command: [chat.program, "chats"]
        stdout: StdioCollector {
            onStreamFinished: {
                try { chat.history = JSON.parse(text); } catch (e) { chat.history = []; }
                // the panel was closed in the middle of something: go on there
                if (chats.first && chat.empty && !chat.busy && chat.history.length > 0 && Date.now() - chat.history[0].time < 15 * 60000)
                    chat.open(chat.history[0].id);
                chats.first = false;
            }
        }
    }
    Process {
        id: removing
        onExited: chats.running = true
    }
    Process {
        id: lookup
        property bool done: false
        property var then: null   // what was just connected, to show it
        running: true
        command: [chat.program, "ais"]
        stdout: StdioCollector {
            onStreamFinished: {
                var v;
                try { v = JSON.parse(text); } catch (e) { v = null; }
                if (v && v.ais) chat.ais = v.ais;
                lookup.done = true;
                if (lookup.then) {
                    chat.view = "ais";
                    chat.tool = lookup.then.tool;
                    aiList.positionViewAtBeginning();
                    lookup.then = null;
                }
                // asking the tools takes seconds: the known ones show meanwhile
                // and without an AI that can answer, the person may have just signed in
                if (v && (v.old || !chat.ready) && !asked.running) asked.running = true;
            }
        }
    }
    Process {
        id: asked
        command: [chat.program, "ais", "new"]
        stdout: StdioCollector {
            onStreamFinished: {
                var v;
                try { v = JSON.parse(text); } catch (e) { return; }
                if (v.ais && v.ais.length > 0) chat.ais = v.ais;
            }
        }
    }
    FileView {
        path: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/toren-assistant/panel.json"
        printErrors: false
        blockLoading: true
        onAdapterUpdated: writeAdapter()
        JsonAdapter { id: saved; property string ai: "" }
    }

    // ── head ──
    Item {
        id: head
        anchors { left: parent.left; right: parent.right; top: parent.top }
        height: 52
        Orb { id: face; anchors { left: parent.left; leftMargin: 18; verticalCenter: parent.verticalCenter } busy: chat.busy }
        Text {
            anchors { left: face.right; leftMargin: 11; verticalCenter: parent.verticalCenter }
            text: chat.view === "history" ? "Chats" : chat.view === "limits" ? "Toren" : chat.view === "ais" ? "Models" : chat.view === "connect" ? "Add an AI" : chat.waiting ? (chat.looking ? "Looking at the hardware" : "Thinking") : chat.busy ? "Answering" : "Toren"
            color: Look.ink
            font.pixelSize: 14; font.weight: Font.DemiBold
        }
        Rectangle {
            anchors.centerIn: parent
            width: tabs.width + 6; height: 32; radius: 16
            color: Look.fill
            Row {
                id: tabs
                anchors.centerIn: parent
                Repeater {
                    model: [{ name: "Chat", view: "chat" }, { name: "Limits", view: "limits" }]
                    Rectangle {
                        id: top
                        required property var modelData
                        readonly property bool on: (chat.view === "limits") === (modelData.view === "limits")
                        width: 74; height: 26; radius: 13
                        color: on ? Qt.alpha(Look.accent, 0.2) : topArea.containsMouse ? Look.fillHover : "transparent"
                        Behavior on color { ColorAnimation { duration: 120 } }
                        Text { anchors.centerIn: parent; text: top.modelData.name; color: top.on ? Look.ink : Look.dim; font.pixelSize: 13 }
                        MouseArea {
                            id: topArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: { chat.view = top.modelData.view; input.forceActiveFocus(); }
                        }
                    }
                }
            }
        }
        Row {
            anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
            spacing: 2
            Icon { symbol: "edit_square"; enabled: !chat.busy && (!chat.empty || chat.view !== "chat"); onClicked: chat.fresh() }
            Icon {
                symbol: "history"; on: chat.view === "history"; enabled: !chat.busy
                onClicked: chat.view = on ? "chat" : "history"
            }
            Icon { symbol: "close"; onClicked: chat.closeRequested() }
        }
    }

    Item {
        id: middle
        anchors { left: parent.left; right: parent.right; top: head.bottom; bottom: foot.top }
        clip: true

        // ── nothing said yet ──
        Column {
            id: hello
            visible: chat.empty && chat.view === "chat"
            width: parent.width
            anchors.verticalCenter: parent.verticalCenter
            spacing: 18
            Orb { width: 58; height: 58; anchors.horizontalCenter: parent.horizontalCenter }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: chat.ready || !lookup.done || asked.running ? "What can I help you with?" : "Connect an AI first"
                color: Look.ink
                font.pixelSize: 19; font.weight: Font.Medium
            }
            Text {
                visible: !chat.ready && lookup.done && !asked.running
                width: Math.min(420, parent.width - 40)
                anchors.horizontalCenter: parent.horizontalCenter
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                lineHeight: 1.25
                text: "This panel uses the AI tools on your computer. Open OpenCode, type /connect and sign in to a provider. OpenRouter has free models. Or install Claude Code, Codex, Antigravity, Gemini CLI, Copilot or Grok and sign in there. Ollama runs without an account."
                color: Look.dim; font.pixelSize: 13
            }
            Rectangle {
                visible: !chat.ready && lookup.done && !asked.running
                anchors.horizontalCenter: parent.horizontalCenter
                width: ownText.implicitWidth + 32; height: 34; radius: 17
                color: ownArea.containsMouse ? Qt.lighter(Look.accent, 1.12) : Look.accent
                Text { id: ownText; anchors.centerIn: parent; text: "Add an AI with a key, or a local one"; color: Look.onAccent; font.pixelSize: 13; font.weight: Font.DemiBold }
                MouseArea { id: ownArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: chat.view = "connect" }
            }
            Row {
                visible: chat.ready
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 8
                Repeater {
                    model: ["Tips for longer battery", "Explain a command", "Write a short email"]
                    Rectangle {
                        id: idea
                        required property string modelData
                        width: ideaText.implicitWidth + 26; height: 32; radius: 16
                        color: ideaArea.containsMouse ? Look.fillHover : Look.fill
                        border.color: Look.line
                        Text { id: ideaText; anchors.centerIn: parent; text: idea.modelData; color: Look.dim; font.pixelSize: 13 }
                        MouseArea {
                            id: ideaArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (idea.modelData === "Tips for longer battery") return chat.send("Give me the best tips for longer battery life on this laptop.");
                                input.text = idea.modelData === "Explain a command" ? "Explain this command: " : "Write a short email to ";
                                input.cursorPosition = input.length;
                                input.forceActiveFocus();
                            }
                        }
                    }
                }
            }
        }

        // ── the chat ──
        ListView {
            id: list
            property bool follow: true
            visible: !chat.empty && chat.view === "chat"
            anchors { fill: parent; leftMargin: 20; rightMargin: 20 }
            topMargin: 8; bottomMargin: 16
            spacing: 16
            // all of them, so that the end of the chat is where it is said to be
            cacheBuffer: 100000
            boundsBehavior: Flickable.StopAtBounds
            // a mouse that is pulled over a text selects it; a finger scrolls
            Component.onCompleted: if ("acceptedButtons" in list) list["acceptedButtons"] = Qt.NoButton
            model: messages
            delegate: Message { width: list.width }
            footer: Item {
                width: list.width
                height: chat.waiting ? 34 : 0
                Row {
                    visible: chat.waiting
                    anchors { left: parent.left; bottom: parent.bottom }
                    spacing: 5
                    Repeater {
                        model: 3
                        Rectangle {
                            id: dot
                            required property int index
                            width: 6; height: 6; radius: 3; color: Look.accent
                            SequentialAnimation on opacity {
                                running: chat.waiting; loops: Animation.Infinite
                                PauseAnimation { duration: dot.index * 160 }
                                NumberAnimation { to: 0.2; duration: 320 }
                                NumberAnimation { to: 1; duration: 320 }
                                PauseAnimation { duration: (2 - dot.index) * 160 }
                            }
                        }
                    }
                }
            }
            readonly property real endY: Math.max(originY - topMargin, originY + contentHeight + bottomMargin - height)
            function toEnd() { contentY = endY; }
            onMovementEnded: follow = atYEnd
            onContentHeightChanged: if (follow) Qt.callLater(toEnd)
            onHeightChanged: if (follow) Qt.callLater(toEnd)
            WheelHandler {
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                onWheel: e => {
                    var step = e.pixelDelta.y || e.angleDelta.y * 0.6;
                    list.contentY = Math.max(list.originY - list.topMargin, Math.min(list.endY, list.contentY - step));
                    list.follow = list.contentY >= list.endY - 4;
                }
            }
        }

        // ── older chats ──
        ListView {
            id: historyList
            visible: chat.view === "history"
            anchors { fill: parent; leftMargin: 10; rightMargin: 10; bottomMargin: 8 }
            boundsBehavior: Flickable.StopAtBounds
            spacing: 2
            model: chat.history
            delegate: Rectangle {
                id: old
                required property var modelData
                width: historyList.width; height: 48; radius: 12
                color: oldArea.containsMouse || bin.hovered ? Look.fillHover : modelData.id === chat.chatId ? Look.fill : "transparent"
                MouseArea { id: oldArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: chat.open(old.modelData.id) }
                Column {
                    anchors { left: parent.left; leftMargin: 12; right: bin.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
                    spacing: 2
                    Text { width: parent.width; text: old.modelData.title; textFormat: Text.PlainText; elide: Text.ElideRight; color: Look.ink; font.pixelSize: 13 }
                    Text { text: Parts.ago(old.modelData.time, Date.now()); color: Look.dim; font.pixelSize: 11 }
                }
                Icon {
                    id: bin
                    readonly property bool hovered: hover.hovered
                    anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                    symbol: "delete"
                    HoverHandler { id: hover }
                    onClicked: {
                        if (removing.running) return;
                        removing.command = [chat.program, "delete", old.modelData.id];
                        removing.running = true;
                        if (old.modelData.id === chat.chatId) { messages.clear(); chat.chatId = ""; }
                    }
                }
            }
            Text {
                visible: chat.history.length === 0
                anchors.centerIn: parent
                text: "No chats yet"; color: Look.dim; font.pixelSize: 13
            }
        }

        // ── what is left ──
        Limits {
            anchors.fill: parent
            visible: chat.view === "limits"
            program: chat.program
        }

        // ── one more AI ──
        Connect {
            anchors.fill: parent
            visible: chat.view === "connect"
            program: chat.program
            onConnected: v => { lookup.then = v; lookup.running = true; }
            onChanged: lookup.running = true
            onToolChosen: name => { chat.view = "ais"; chat.tool = name; aiList.positionViewAtBeginning(); }
        }

        // ── the AIs ──
        Item {
            id: picker
            visible: chat.view === "ais"
            anchors { fill: parent; leftMargin: 14; rightMargin: 14; bottomMargin: 10 }

            Rectangle {
                id: findBox
                anchors { left: parent.left; right: parent.right; top: parent.top }
                height: 38; radius: 12
                color: Look.fill
                border.color: find.activeFocus ? Qt.alpha(Look.accent, 0.45) : Look.line
                Text { id: glass; anchors { left: parent.left; leftMargin: 12; verticalCenter: parent.verticalCenter } text: "search"; color: Look.dim; font.family: "Material Symbols Rounded"; font.pixelSize: 18 }
                TextInput {
                    id: find
                    anchors { left: glass.right; leftMargin: 8; right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
                    color: Look.ink; selectionColor: Look.accent; selectedTextColor: Look.onAccent
                    font.pixelSize: 14
                    clip: true
                    onTextChanged: aiList.positionViewAtBeginning()
                    Keys.onEscapePressed: { chat.view = "chat"; input.forceActiveFocus(); }
                    onAccepted: if (chat.offered.length > 0) chat.use(chat.offered[0])
                    Text { visible: find.length === 0; text: "Search " + chat.ais.length + " models"; color: Qt.alpha(Look.dim, 0.7); font.pixelSize: 14 }
                }
            }
            Flow {
                id: toolRow
                anchors { left: parent.left; right: parent.right; top: findBox.bottom; topMargin: 10 }
                spacing: 6
                Repeater {
                    model: chat.tools
                    Rectangle {
                        id: tab
                        required property string modelData
                        // a search looks at all of them
                        readonly property bool on: chat.tool === modelData && find.text === ""
                        width: tabText.implicitWidth + 24; height: 30; radius: 15
                        color: on ? Qt.alpha(Look.accent, 0.2) : tabArea.containsMouse ? Look.fillHover : Look.fill
                        border.color: on ? Qt.alpha(Look.accent, 0.4) : Look.line
                        Text { id: tabText; anchors.centerIn: parent; text: tab.modelData; color: tab.on ? Look.ink : Look.dim; font.pixelSize: 13 }
                        MouseArea {
                            id: tabArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: { find.clear(); chat.tool = tab.modelData; aiList.positionViewAtBeginning(); }
                        }
                    }
                }
                Rectangle {
                    width: plus.width + 22; height: 30; radius: 15
                    color: plusArea.containsMouse ? Look.fillHover : "transparent"
                    border.color: Qt.alpha(Look.accent, 0.4)
                    Row {
                        id: plus
                        anchors.centerIn: parent
                        spacing: 4
                        Text { anchors.verticalCenter: parent.verticalCenter; text: "add"; color: Look.accent; font.family: "Material Symbols Rounded"; font.pixelSize: 16 }
                        Text { anchors.verticalCenter: parent.verticalCenter; text: "Add an AI"; color: Look.accent; font.pixelSize: 13 }
                    }
                    MouseArea { id: plusArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: chat.view = "connect" }
                }
            }
            ListView {
                id: aiList
                anchors { left: parent.left; right: parent.right; top: toolRow.bottom; topMargin: 8; bottom: parent.bottom }
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: chat.offered
                delegate: Rectangle {
                    id: one
                    required property var modelData
                    readonly property bool used: chat.ai !== null && chat.ai.id === modelData.id
                    width: aiList.width; height: 40; radius: 10
                    color: oneArea.containsMouse ? Look.fillHover : used ? Look.fill : "transparent"
                    Text {
                        anchors { left: parent.left; leftMargin: 12; right: side.left; rightMargin: 10; verticalCenter: parent.verticalCenter }
                        text: one.modelData.name; textFormat: Text.PlainText; elide: Text.ElideRight
                        color: Look.ink; font.pixelSize: 14
                    }
                    Row {
                        id: side
                        anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
                        spacing: 8
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: find.text !== "" ? [one.modelData.tool, one.modelData.note].filter(t => t).join(" · ") : one.modelData.note
                            color: one.modelData.note === "Free" ? Look.accent : Look.dim; font.pixelSize: 12
                        }
                        Text {
                            visible: one.used
                            anchors.verticalCenter: parent.verticalCenter
                            text: "check"; color: Look.accent; font.family: "Material Symbols Rounded"; font.pixelSize: 18
                        }
                    }
                    MouseArea { id: oneArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: chat.use(one.modelData) }
                }
                Text {
                    visible: aiList.count === 0
                    anchors.centerIn: parent
                    text: asked.running ? "Looking for models" : "Nothing found"; color: Look.dim; font.pixelSize: 13
                }
            }
        }
    }

    // ── the question ──
    Item {
        id: foot
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: field.height + 14
        Rectangle {
            id: field
            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 14; rightMargin: 14 }
            height: Math.min(input.implicitHeight, 120) + 58
            radius: 16
            color: Look.fill
            border.color: input.activeFocus ? Qt.alpha(Look.accent, 0.45) : Look.line
            Behavior on border.color { ColorAnimation { duration: 150 } }
            Flickable {
                id: typed
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: 14; topMargin: 12 }
                height: Math.min(input.implicitHeight, 120)
                contentHeight: input.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                TextEdit {
                    id: input
                    width: typed.width
                    focus: true
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.Wrap
                    color: Look.ink; selectionColor: Look.accent; selectedTextColor: Look.onAccent
                    font.pixelSize: 14
                    selectByMouse: true
                    onCursorRectangleChanged: {
                        if (cursorRectangle.y < typed.contentY) typed.contentY = cursorRectangle.y;
                        else if (cursorRectangle.y + cursorRectangle.height > typed.contentY + typed.height)
                            typed.contentY = cursorRectangle.y + cursorRectangle.height - typed.height;
                    }
                    Keys.onPressed: e => {
                        if (input.selectedText === "" && Clip.key(e)) {
                            e.accepted = true;
                        } else if ((e.key === Qt.Key_Return || e.key === Qt.Key_Enter) && !(e.modifiers & Qt.ShiftModifier)) {
                            e.accepted = true;
                            sendButton.go();
                        } else if (e.key === Qt.Key_Escape) {
                            e.accepted = true;
                            if (chat.view !== "chat") chat.view = "chat";
                            else chat.closeRequested();
                        }
                    }
                }
                Text {
                    visible: input.length === 0 && input.preeditText === ""
                    text: chat.empty ? "Ask anything" : "Ask a follow-up"
                    color: Qt.alpha(Look.dim, 0.7); font.pixelSize: 14
                }
            }
            Rectangle {
                id: chip
                anchors { left: parent.left; bottom: parent.bottom; margins: 9 }
                visible: chat.ai !== null
                width: chipRow.width + 18; height: 28; radius: 14
                opacity: chat.busy ? 0.5 : 1
                color: chipArea.containsMouse || chat.view === "ais" ? Look.fillHover : "transparent"
                Row {
                    id: chipRow
                    anchors.centerIn: parent
                    spacing: 4
                    Text { text: chat.ai ? chat.ai.tool : ""; color: Look.ink; font.pixelSize: 12; font.weight: Font.Medium; anchors.verticalCenter: parent.verticalCenter }
                    Text { text: chat.ai ? "· " + chat.ai.name : ""; textFormat: Text.PlainText; color: Look.dim; font.pixelSize: 12; width: Math.min(implicitWidth, 320); elide: Text.ElideRight; anchors.verticalCenter: parent.verticalCenter }
                    Text { text: "keyboard_arrow_up"; color: Look.dim; font.family: "Material Symbols Rounded"; font.pixelSize: 16; rotation: chat.view === "ais" ? 180 : 0; anchors.verticalCenter: parent.verticalCenter }
                }
                MouseArea { id: chipArea; anchors.fill: parent; hoverEnabled: true; enabled: !chat.busy; cursorShape: Qt.PointingHandCursor; onClicked: chat.view = chat.view === "ais" ? "chat" : "ais" }
            }
            Icon {
                id: sendButton
                function go() {
                    if (chat.busy || !input.text.trim() || !chat.ai) return;
                    var text = input.text;
                    input.clear();
                    chat.send(text);
                }
                anchors { right: parent.right; bottom: parent.bottom; margins: 9 }
                strong: true
                enabled: chat.busy || input.text.trim() !== ""
                symbol: chat.busy ? "stop" : "arrow_upward"
                onClicked: chat.busy ? chat.stop() : go()
            }
        }
    }
}
