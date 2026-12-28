//@ pragma UseQApplication
//@ pragma AppId toren-assistant
import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import Quickshell.Wayland

// The window. It runs only while it is open, or until a running answer is
// saved, so an unused assistant costs no memory.
ShellRoot {
    id: root
    property bool leaving: false

    function close() {
        root.leaving = true;
        if (!chat.busy) Qt.quit();
    }

    IpcHandler {
        target: "assistant"
        function toggle(): void {
            if (root.leaving) root.leaving = false;
            else root.close();
        }
    }

    PanelWindow {
        id: win
        visible: !root.leaving
        // at the top of the screen, just under the bar
        anchors.top: true
        margins.top: 12
        exclusiveZone: 0
        implicitWidth: 600
        implicitHeight: 580
        color: "transparent"
        WlrLayershell.namespace: "toren-assistant"
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.OnDemand

        Chat {
            id: chat
            anchors.fill: parent
            onCloseRequested: root.close()
            onBusyChanged: if (!busy && root.leaving) Qt.quit()
        }
    }

    // a click anywhere else closes it
    HyprlandFocusGrab {
        windows: [win]
        active: win.visible
        onCleared: root.close()
    }
}
