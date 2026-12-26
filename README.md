# Toren Assistant

A chat panel for the desktop that uses the AI tools already on the computer, with the account you are signed in with there. Made for [Toren Linux](https://github.com/mohitjoer/Toren-Linux).

**Early version.** It chats: type, get the answer as it is written, ask on, go back to older chats, change the AI in the middle of a chat. Works with Claude Code and OpenCode (its free models).

Later: safe actions on the computer after you allow them, voice, spoken answers.

| Folder | What it is |
|---|---|
| [`src/`](src) | `toren-assistant`, in Rust: runs the AI tools and saves the chats |
| [`panel/`](panel) | The panel, in Quickshell |

## Safety

- The AI can only talk. Every tool it has (commands, files, web) is off, and it runs in an empty folder.
- What you type goes to the company of the AI you choose.
- Chats are saved in `~/.local/state/toren-assistant`, readable by you only.
- Answers cannot load pictures or HTML, and only web links open.
- Nothing runs while the panel is closed.

## Install

    ./install.sh

Needs Rust, Quickshell, a Wayland desktop with layer-shell (Hyprland), and Claude Code or OpenCode. `./install.sh remove` takes it away.

[MIT license](LICENSE)
