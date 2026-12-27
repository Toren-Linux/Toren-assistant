pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import "parts.js" as Parts

// One message: the person's in a bubble on the right, the AI's as plain text.
Item {
    id: msg
    required property string role
    required property string text
    required property string ai
    required property bool stopped
    required property bool looked
    readonly property bool mine: role === "user"
    readonly property var parts: mine ? [] : Parts.split(text)
    implicitHeight: mine ? bubble.height : column.height

    Rectangle {
        id: bubble
        visible: msg.mine
        anchors.right: parent.right
        width: Math.min(said.implicitWidth + 28, msg.width * 0.82)
        height: said.implicitHeight + 18
        radius: 16; bottomRightRadius: 5
        color: Qt.alpha(Look.accent, 0.16)
        border.color: Qt.alpha(Look.accent, 0.22)
        TextEdit {
            id: said
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 14 }
            text: msg.mine ? msg.text : ""
            textFormat: TextEdit.PlainText
            wrapMode: TextEdit.Wrap
            readOnly: true; selectByMouse: true; persistentSelection: true
            onSelectedTextChanged: Clip.selected(this)
            Keys.onPressed: e => { if (Clip.key(e)) e.accepted = true; }
            color: Look.ink; selectionColor: Look.accent; selectedTextColor: Look.onAccent
            font.pixelSize: 14
        }
    }

    Column {
        id: column
        visible: !msg.mine
        width: parent.width
        spacing: 8
        Repeater {
            // by number, so that growing text does not build everything anew
            model: msg.parts.length
            Item {
                id: part
                required property int index
                readonly property var p: msg.parts[index] || ({ code: false, text: "", lang: "" })
                width: column.width
                height: p.code ? box.height : prose.height
                TextEdit {
                    id: prose
                    visible: !part.p.code
                    width: parent.width
                    text: part.p.code ? "" : part.p.text
                    textFormat: msg.role === "error" ? TextEdit.PlainText : TextEdit.MarkdownText
                    wrapMode: TextEdit.Wrap
                    readOnly: true; selectByMouse: true; persistentSelection: true
                    onSelectedTextChanged: Clip.selected(this)
                    Keys.onPressed: e => { if (Clip.key(e)) e.accepted = true; }
                    color: msg.role === "error" ? Look.alert : Look.ink
                    selectionColor: Look.accent; selectedTextColor: Look.onAccent
                    font.pixelSize: 14
                    onLinkActivated: link => { if (Parts.isWeb(link)) Quickshell.execDetached(["xdg-open", link]); }
                    HoverHandler { cursorShape: prose.hoveredLink ? Qt.PointingHandCursor : Qt.IBeamCursor }
                }
                Rectangle {
                    id: box
                    visible: part.p.code
                    width: parent.width
                    height: visible ? code.implicitHeight + 24 : 0
                    radius: 10
                    color: Qt.rgba(0, 0, 0, 0.3)
                    border.color: Look.line
                    TextEdit {
                        id: code
                        anchors { left: parent.left; right: copy.left; top: parent.top; margins: 12 }
                        text: part.p.code ? part.p.text : ""
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.WrapAnywhere
                        readOnly: true; selectByMouse: true; persistentSelection: true
                        onSelectedTextChanged: Clip.selected(this)
                        Keys.onPressed: e => { if (Clip.key(e)) e.accepted = true; }
                        color: Look.ink; selectionColor: Look.accent; selectedTextColor: Look.onAccent
                        font.family: Look.mono; font.pixelSize: 13
                    }
                    Icon {
                        id: copy
                        anchors { right: parent.right; top: parent.top; margins: 5 }
                        size: 26
                        symbol: copied.running ? "check" : "content_copy"
                        on: copied.running
                        onClicked: { Clip.copy(part.p.text); copied.restart(); }
                        Timer { id: copied; interval: 1500 }
                    }
                }
            }
        }
        Row {
            visible: msg.text !== ""
            spacing: 6
            Icon {
                id: copyAll
                size: 24
                symbol: done.running ? "check" : "content_copy"
                on: done.running
                onClicked: { Clip.copy(msg.text); done.restart(); }
                Timer { id: done; interval: 1500 }
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: [msg.ai, msg.looked ? "looked at the hardware" : "", msg.stopped ? "stopped" : ""].filter(t => t).join(" · ")
                textFormat: Text.PlainText
                color: Look.dim
                font.pixelSize: 11
            }
        }
    }
}
