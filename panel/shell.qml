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
        anchors.bottom: true
        // lower on a screen that is too short for it
        margins.bottom: Math.max(20, Math.min(130, (win.screen?.height ?? 1080) - implicitHeight - 50))
        exclusionMode: ExclusionMode.Ignore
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
