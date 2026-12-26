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
        margins.bottom: 84
        exclusionMode: ExclusionMode.Ignore
        implicitWidth: 600
        implicitHeight: 640
        color: "transparent"
        WlrLayershell.namespace: "toren-assistant"
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.OnDemand
        // clicks beside the card reach what is behind it
        mask: Region { item: chat }

        Chat {
            id: chat
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
            height: Math.min(wantedHeight, win.height)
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
