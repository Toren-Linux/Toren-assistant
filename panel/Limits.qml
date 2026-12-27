pragma ComponentBehavior: Bound
import QtQuick
import Quickshell.Io
import "parts.js" as Parts

// How much of each AI is left. The tools are asked each time this opens, which
// takes seconds: what they said last shows meanwhile.
Item {
    id: page
    required property string program
    property var tools: []
    property real time: 0
    property real now: Date.now()
    readonly property bool asking: asked.running

    function take(text) {
        var v;
        try { v = JSON.parse(text); } catch (e) { return; }
        if (!v.usage) return;
        page.tools = v.usage;
        page.time = v.time;
        page.now = Date.now();
    }
    function ask() { if (!asked.running) asked.running = true; }
    onVisibleChanged: if (visible) known.running = true

    Process {
        id: known
        command: [page.program, "usage"]
        stdout: StdioCollector {
            onStreamFinished: {
                page.take(text);
                if (Date.now() - page.time > 60000) page.ask();
            }
        }
    }
    Process {
        id: asked
        command: [page.program, "usage", "new"]
        stdout: StdioCollector { onStreamFinished: page.take(text) }
    }
    Timer { interval: 30000; repeat: true; running: page.visible; onTriggered: page.now = Date.now() }

    ListView {
        id: cards
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: base.top; leftMargin: 14; rightMargin: 14 }
        clip: true
        spacing: 8
        boundsBehavior: Flickable.StopAtBounds
        model: page.tools
        delegate: Rectangle {
            id: card
            required property var modelData
            width: cards.width
            height: inside.height + 26
            radius: 14
            color: Look.fill
            border.color: Look.line
            Column {
                id: inside
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: 13; leftMargin: 15; rightMargin: 15 }
                spacing: 11
                Item {
                    width: parent.width; height: title.height
                    Text { id: title; text: card.modelData.tool; color: Look.ink; font.pixelSize: 14; font.weight: Font.DemiBold }
                    Text {
                        anchors { right: parent.right; baseline: title.baseline }
                        text: card.modelData.state === "signin" ? "Not signed in" : card.modelData.plan || ""
                        textFormat: Text.PlainText; color: Look.dim; font.pixelSize: 12
                    }
                }
                Repeater {
                    model: card.modelData.limits || []
                    Column {
                        id: one
                        required property var modelData
                        readonly property bool low: modelData.used > 85
                        width: inside.width
                        spacing: 6
                        Item {
                            width: parent.width; height: label.height
                            Text { id: label; text: one.modelData.name; textFormat: Text.PlainText; color: Look.dim; font.pixelSize: 12 }
                            Text {
                                anchors.right: parent.right
                                text: Parts.left(one.modelData.used)
                                color: one.low ? Look.alert : Look.ink; font.pixelSize: 12; font.weight: Font.Medium
                            }
                        }
                        Rectangle {
                            width: parent.width; height: 6; radius: 3
                            color: Look.fillHover
                            Rectangle {
                                readonly property real part: 1 - one.modelData.used / 100
                                width: part <= 0 ? 0 : Math.max(6, parent.width * part)
                                height: 6; radius: 3
                                color: one.low ? Look.alert : Look.accent
                            }
                        }
                        Text {
                            visible: text !== ""
                            text: [one.modelData.count ? one.modelData.count + " used" : "", Parts.resets(one.modelData)].filter(t => t).join(" · ")
                            textFormat: Text.PlainText; color: Look.dim; font.pixelSize: 11
                        }
                    }
                }
                Text {
                    width: parent.width
                    visible: text !== ""
                    text: card.modelData.state === "signin" ? "Run " + card.modelData.program + " in a terminal once and sign in." : card.modelData.note || ""
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    color: card.modelData.alert ? Look.alert : Look.dim; font.pixelSize: 12
                }
                Text {
                    visible: Parts.isWeb(card.modelData.link || "")
                    text: "See it on the website"
                    color: Look.accent; font.pixelSize: 12
                    font.underline: linkArea.containsMouse
                    MouseArea { id: linkArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Qt.openUrlExternally(card.modelData.link) }
                }
            }
        }
        Text {
            visible: page.tools.length === 0
            anchors.centerIn: parent
            text: page.asking ? "Asking your AI tools" : "No AI tools found"; color: Look.dim; font.pixelSize: 13
        }
    }
    Item {
        id: base
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: 18; rightMargin: 14 }
        height: 36
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: page.asking ? "Checking" : page.time ? "Checked " + Parts.ago(page.time, page.now) : ""
            color: Look.dim; font.pixelSize: 11
        }
        Icon {
            anchors { right: parent.right; verticalCenter: parent.verticalCenter }
            symbol: "refresh"; size: 28; enabled: !page.asking
            onClicked: page.ask()
        }
    }
}
