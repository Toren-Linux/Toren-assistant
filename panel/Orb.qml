import QtQuick
import QtQuick.Shapes

// The assistant's face: a ring of light that turns while it thinks.
Item {
    id: orb
    property bool busy: false
    property real thick: Math.max(1.5, width * 0.07)
    implicitWidth: 22
    implicitHeight: 22

    Item {
        id: ring
        anchors.fill: parent
        Shape {
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: -1
                fillRule: ShapePath.OddEvenFill
                fillGradient: ConicalGradient {
                    centerX: orb.width / 2; centerY: orb.height / 2
                    GradientStop { position: 0; color: Look.accent }
                    GradientStop { position: 0.35; color: Look.accent2 }
                    GradientStop { position: 0.7; color: Qt.alpha(Look.accent, 0.12) }
                    GradientStop { position: 1; color: Look.accent }
                }
                PathAngleArc { centerX: orb.width / 2; centerY: orb.height / 2; radiusX: orb.width / 2; radiusY: radiusX; startAngle: 0; sweepAngle: 360 }
                PathAngleArc { centerX: orb.width / 2; centerY: orb.height / 2; radiusX: orb.width / 2 - orb.thick; radiusY: radiusX; startAngle: 0; sweepAngle: 360; moveToStart: true }
            }
        }
        RotationAnimation on rotation { running: orb.busy && orb.visible; loops: Animation.Infinite; from: 0; to: 360; duration: 1400 }
    }
    Rectangle {
        id: core
        anchors.centerIn: parent
        width: parent.width * 0.3; height: width; radius: width / 2
        color: Look.accent
        SequentialAnimation on scale {
            running: orb.busy && orb.visible
            loops: Animation.Infinite
            onStopped: core.scale = 1
            NumberAnimation { to: 0.55; duration: 600; easing.type: Easing.InOutSine }
            NumberAnimation { to: 1; duration: 600; easing.type: Easing.InOutSine }
        }
    }
}
