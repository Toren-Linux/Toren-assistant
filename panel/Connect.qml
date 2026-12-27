pragma ComponentBehavior: Bound
import QtQuick
import Quickshell.Io
import "parts.js" as Parts

// Connects an AI with a key of the person, or one that runs on this computer.
Item {
    id: page
    required property string program
    property var connections: []
    property var tools: []
    property var place: Parts.places[0]
    property string problem: ""
    readonly property bool other: place.name === "Other"
    signal connected(var v)
    signal changed()
    signal toolChosen(string name)

    onVisibleChanged: {
        key.clear();
        page.problem = "";
        if (visible) { known.running = true; tools.running = true; key.forceActiveFocus(); }
    }
    function pick(p) {
        page.place = p;
        page.problem = "";
        key.clear();
        address.text = p.address;
        name.text = p.name === "Other" ? "" : p.name;
        (page.other ? name : p.keys ? key : address).forceActiveFocus();
    }
    function go() {
        if (adding.running) return;
        page.problem = "";
        adding.what = JSON.stringify({ name: name.text, address: address.text, key: key.text });
        adding.stdinEnabled = true;
        adding.running = true;
    }
    Component.onCompleted: { address.text = place.address; name.text = place.name; }

    Process {
        id: known
        command: [page.program, "connections"]
        stdout: StdioCollector { onStreamFinished: { try { page.connections = JSON.parse(text); } catch (e) { page.connections = []; } } }
    }
    Process {
        id: tools
        command: [page.program, "tools"]
        stdout: StdioCollector { onStreamFinished: { try { page.tools = JSON.parse(text); } catch (e) { page.tools = []; } } }
    }
    Process {
        id: adding
        property string what: ""
        command: [page.program, "connect"]
        onStarted: { write(what); what = ""; stdinEnabled = false; }
        stdout: StdioCollector {
            onStreamFinished: {
                var v;
                try { v = JSON.parse(text); } catch (e) { v = { type: "error", text: "That did not work. Try again." }; }
                if (v.type === "connected") { key.clear(); page.connected(v); }
                else page.problem = v.text;
            }
        }
    }
    Process {
        id: removing
        onExited: { known.running = true; page.changed(); }
    }

    component Field: Rectangle {
        id: field
        property alias text: line.text
        property alias secret: line.secret
        property string hint: ""
        function clear() { line.clear(); }
        function forceActiveFocus() { line.forceActiveFocus(); }
        width: parent.width; height: 38; radius: 12
        color: Look.fill
        border.color: line.activeFocus ? Qt.alpha(Look.accent, 0.45) : Look.line
        TextInput {
            id: line
            property bool secret: false
            anchors { left: parent.left; right: parent.right; leftMargin: 13; rightMargin: 13; verticalCenter: parent.verticalCenter }
            color: Look.ink; selectionColor: Look.accent; selectedTextColor: Look.onAccent
            font.pixelSize: 14
            clip: true
            selectByMouse: true
            echoMode: secret ? TextInput.Password : TextInput.Normal
            inputMethodHints: secret ? Qt.ImhSensitiveData | Qt.ImhNoPredictiveText : Qt.ImhNone
            onAccepted: page.go()
            Text { visible: line.length === 0; text: field.hint; color: Qt.alpha(Look.dim, 0.7); font.pixelSize: 14 }
        }
    }

    Flickable {
        anchors { fill: parent; leftMargin: 14; rightMargin: 14; bottomMargin: 8 }
        contentHeight: all.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Column {
            id: all
            width: parent.width
            spacing: 10
            Text { text: "AI tools"; color: Look.ink; font.pixelSize: 13; font.weight: Font.DemiBold }
            Flow {
                width: parent.width
                spacing: 6
                Repeater {
                    model: page.tools
                    Rectangle {
                        id: tool
                        required property var modelData
                        width: toolRow.width + 22; height: 30; radius: 15
                        color: toolArea.containsMouse ? Look.fillHover : modelData.here ? Look.fill : "transparent"
                        border.color: Look.line
                        Row {
                            id: toolRow
                            anchors.centerIn: parent
                            spacing: 5
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: tool.modelData.here ? "check" : "download"
                                color: tool.modelData.here ? Look.accent : Look.dim
                                font.family: "Material Symbols Rounded"; font.pixelSize: 16
                            }
                            Text { anchors.verticalCenter: parent.verticalCenter; text: tool.modelData.name; color: tool.modelData.here ? Look.ink : Look.dim; font.pixelSize: 13 }
                        }
                        MouseArea {
                            id: toolArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (tool.modelData.here) page.toolChosen(tool.modelData.name);
                                else if (Parts.isWeb(tool.modelData.site)) Qt.openUrlExternally(tool.modelData.site);
                            }
                        }
                    }
                }
            }
            Text {
                width: parent.width; wrapMode: Text.Wrap
                text: "Those with a check are installed. The others open a page that says how to install them. Sign in to each once, in a terminal."
                color: Look.dim; font.pixelSize: 12
            }
            Text { topPadding: 6; text: "With your own key, or a local model"; color: Look.ink; font.pixelSize: 13; font.weight: Font.DemiBold }
            Flow {
                width: parent.width
                spacing: 6
                Repeater {
                    model: Parts.places
                    Rectangle {
                        id: chip
                        required property var modelData
                        readonly property bool on: page.place.name === modelData.name
                        width: chipText.implicitWidth + 24; height: 30; radius: 15
                        color: on ? Qt.alpha(Look.accent, 0.2) : chipArea.containsMouse ? Look.fillHover : Look.fill
                        border.color: on ? Qt.alpha(Look.accent, 0.4) : Look.line
                        Text { id: chipText; anchors.centerIn: parent; text: chip.modelData.name; color: chip.on ? Look.ink : Look.dim; font.pixelSize: 13 }
                        MouseArea { id: chipArea; anchors.fill: parent; hoverEnabled: true; enabled: !adding.running; cursorShape: Qt.PointingHandCursor; onClicked: page.pick(chip.modelData) }
                    }
                }
            }
            Text {
                visible: text !== ""
                width: parent.width; wrapMode: Text.Wrap
                text: page.place.about; color: Look.dim; font.pixelSize: 12
            }
            Field { id: name; visible: page.other; hint: "Name" }
            Field { id: address; visible: !page.place.keys; hint: "Address, such as http://127.0.0.1:8000/v1" }
            Field { id: key; visible: page.other || !!page.place.keys; secret: true; hint: page.other ? "Key, if it needs one" : "Paste your key" }
            Text {
                visible: page.problem !== ""
                width: parent.width; wrapMode: Text.Wrap
                text: page.problem; textFormat: Text.PlainText; color: Look.alert; font.pixelSize: 12
            }
            Item {
                width: parent.width; height: 32
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !!page.place.keys
                    text: "Get a key"
                    color: Look.accent; font.pixelSize: 13; font.underline: keysArea.containsMouse
                    MouseArea { id: keysArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Qt.openUrlExternally(page.place.keys) }
                }
                Rectangle {
                    id: add
                    readonly property bool can: !adding.running && address.text.trim() !== "" && name.text.trim() !== "" && (!page.place.keys || key.text.trim() !== "")
                    anchors.right: parent.right
                    width: addText.implicitWidth + 32; height: 32; radius: 16
                    opacity: can || adding.running ? 1 : 0.4
                    color: addArea.containsMouse && can ? Qt.lighter(Look.accent, 1.12) : Look.accent
                    Text { id: addText; anchors.centerIn: parent; text: adding.running ? "Trying it" : "Connect"; color: Look.onAccent; font.pixelSize: 13; font.weight: Font.DemiBold }
                    MouseArea { id: addArea; anchors.fill: parent; hoverEnabled: true; enabled: add.can; cursorShape: Qt.PointingHandCursor; onClicked: page.go() }
                }
            }
            Text { visible: page.connections.length > 0; topPadding: 4; text: "Connected"; color: Look.dim; font.pixelSize: 12 }
            Repeater {
                model: page.connections
                Rectangle {
                    id: one
                    required property var modelData
                    width: all.width; height: 46; radius: 12
                    color: Look.fill
                    border.color: Look.line
                    Column {
                        anchors { left: parent.left; leftMargin: 13; right: bin.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
                        spacing: 2
                        Text { width: parent.width; text: one.modelData.name; textFormat: Text.PlainText; elide: Text.ElideRight; color: Look.ink; font.pixelSize: 13 }
                        Text { width: parent.width; text: one.modelData.address; textFormat: Text.PlainText; elide: Text.ElideRight; color: Look.dim; font.pixelSize: 11 }
                    }
                    Icon {
                        id: bin
                        anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                        symbol: "delete"; enabled: !removing.running
                        onClicked: { removing.command = [page.program, "disconnect", one.modelData.id]; removing.running = true; }
                    }
                }
            }
            Text {
                width: parent.width; wrapMode: Text.Wrap
                text: "Your key stays on this laptop, in a file only you can read. It goes to nobody but the AI you connect."
                color: Look.dim; font.pixelSize: 11
            }
        }
    }
}
