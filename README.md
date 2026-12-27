# Toren Assistant

A chat panel for the desktop that uses the AI tools already on the computer, with the account you are signed in with there. Made for [Toren Linux](https://github.com/mohitjoer/Toren-Linux).

**Early version.** It chats: type, get the answer as it is written, ask on, go back to older chats, change the AI in the middle of a chat. Works with every model of Claude Code, OpenCode, Antigravity, Grok, Codex, Gemini CLI, Copilot and Ollama, whichever are installed.

The **Limits** tab shows how much of each is left, as far as the tool itself says it. No key or sign-in is read for that.

It knows Toren: the parts of Toren's own agent skills (`/usr/share/toren/shell/agent/skills`) that fit your question go along with it. `echo "no sound" | toren-assistant guide` shows which.

Later: safe actions on the computer after you allow them, voice, spoken answers.

| Folder | What it is |
|---|---|
| [`src/`](src) | `toren-assistant`, in Rust: runs the AI tools and saves the chats |
| [`panel/`](panel) | The panel, in Quickshell |

## Safety

- The AI can only talk. Commands, files and connected services are off in every tool, and it runs in an empty folder. Grok also runs in a box (bubblewrap) without your files, because it keeps some tools whatever it is told. Codex keeps one that changes files, and its own sandbox refuses every change.
- Models that can cost extra say so in the list: OpenRouter's, and those of other companies in Grok.
- What you type goes to the company of the AI you choose. Only models that Ollama runs on this computer keep it here.
- Chats are saved in `~/.local/state/toren-assistant`, readable by you only.
- Answers cannot load pictures or HTML, and only web links open.
- Nothing runs while the panel is closed.

## Install

Toren Linux comes with it: **Super + Z**. Elsewhere, or to try a change:

    ./install.sh

Needs Rust, Quickshell, a Wayland desktop with layer-shell (Hyprland), and one of the AI tools. Grok needs bubblewrap too. `./install.sh remove` takes it away.

[MIT license](LICENSE)
