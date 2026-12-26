pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// The colours Toren takes from the wallpaper, and a quiet dark set without them.
Singleton {
    id: root
    property var c: ({})
    readonly property color back: c.background || "#101214"
    readonly property color ink: c.on_surface || "#e4e4e8"
    readonly property color dim: c.on_surface_variant || "#a9adb4"
    readonly property color accent: c.primary || "#96ccfa"
    readonly property color accent2: c.tertiary || "#e2b6f0"
    readonly property color onAccent: c.on_primary || "#08202f"
    readonly property color alert: c.error || "#ffb4ab"
    readonly property color line: Qt.alpha(ink, 0.1)
    readonly property color fill: Qt.alpha(ink, 0.055)
    readonly property color fillHover: Qt.alpha(ink, 0.11)
    readonly property string mono: "JetBrainsMono Nerd Font"

    FileView {
        path: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/quickshell/user/generated/colors.json"
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoaded: { try { root.c = JSON.parse(text()); } catch (e) { /* half written: it comes again */ } }
    }
}
