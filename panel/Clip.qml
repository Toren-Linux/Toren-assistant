pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import "parts.js" as Parts

// Copies. The panel ends when it is closed, and what it had copied itself
// would end with it: wl-copy stays behind and keeps it.
Singleton {
    id: root
    property Item from: null     // the text in which something is selected

    function selected(edit) {
        if (edit.selectedText === "") return;
        if (root.from && root.from !== edit) root.from.deselect();
        root.from = edit;
    }
    // Ctrl+C, wherever the keyboard is. Says whether there was something.
    function key(e) {
        if (!e.matches(StandardKey.Copy) || !root.from || root.from.selectedText === "") return false;
        root.copy(root.from.selectedText);
        return true;
    }
    function copy(text) {
        keeper.text = Parts.plain(text);
        keeper.stdinEnabled = true;
        keeper.running = true;
    }
    Process {
        id: keeper
        property string text: ""
        command: ["wl-copy", "--type", "text/plain"]
        onStarted: { write(text); stdinEnabled = false; }
    }
}
