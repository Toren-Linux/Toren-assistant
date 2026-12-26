import QtQuick

// A button that is one Material symbol.
Rectangle {
    id: b
    property string symbol: ""
    property bool on: false
    property bool strong: false
    property int size: 30
    signal clicked()
    implicitWidth: size; implicitHeight: size
    radius: height / 2
    opacity: enabled ? 1 : 0.35
    color: strong ? (area.containsMouse ? Qt.lighter(Look.accent, 1.12) : Look.accent)
        : area.containsMouse || on ? Look.fillHover : "transparent"
    Behavior on color { ColorAnimation { duration: 120 } }
    Text {
        anchors.centerIn: parent
        text: b.symbol
        color: b.strong ? Look.onAccent : b.on ? Look.accent : Look.dim
        font.family: "Material Symbols Rounded"
        font.pixelSize: b.size * 0.6
    }
    MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
}
