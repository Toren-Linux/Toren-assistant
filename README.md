# Toren Assistant

A chat panel for the desktop that uses the AI tools already on the computer, with the account you are signed in with there. Made for [Toren Linux](https://github.com/mohitjoer/Toren-Linux).

**Early version.** It chats: type, get the answer as it is written, ask on, go back to older chats, change the AI in the middle of a chat. Works with every model of Claude Code, OpenCode, Antigravity, Grok, Codex, Gemini CLI, Copilot and Ollama, whichever are installed.

**Add an AI** in the list of models connects any other: a company's API with your own key, or a model that LM Studio, llama.cpp or another program serves on this computer or in your network.

Ask how the computer is doing and the AI looks by itself: heat, fans, processor, memory, graphics, free space, battery and the busiest programs. `toren-assistant hardware` shows what it gets.

The **Limits** tab shows how much of each is left, as far as the tool itself says it. The keys and sign-ins of the tools are never read.

It knows Toren: the parts of Toren's own agent skills (`/usr/share/toren/shell/agent/skills`) that fit your question go along with it. `echo "no sound" | toren-assistant guide` shows which.

Later: safe actions on the computer after you allow them, voice, spoken answers.

| Folder | What it is |
|---|---|
| [`src/`](src) | `toren-assistant`, in Rust: runs the AI tools and saves the chats |
| [`panel/`](panel) | The panel, in Quickshell |

## Safety

- The AI can only talk, and ask for the state of the hardware. That is a text this program writes; it only reads, and the AI chooses nothing in it. It holds the names of the busiest programs, and goes to the company of the AI. Commands, files and connected services are off in every tool, and it runs in an empty folder. Grok also runs in a box (bubblewrap) without your files, because it keeps some tools whatever it is told. Codex keeps one that changes files, and its own sandbox refuses every change.
- Models that can cost extra or need another account say so in the list: OpenRouter's, those of other companies in Grok, Ollama's cloud models, and models connected with your own key (except OpenRouter's free ones). Models that only work inside OpenCode are marked too.
- What you type goes to the company of the AI you choose. Only models that run on this computer keep it here.
- Keys you add are saved in `~/.local/state/toren-assistant/own` (or under `$XDG_STATE_HOME`), readable by you only and not encrypted. Remote addresses must use https; plain http is allowed only on this computer or in your home network.
- Chats are saved in `~/.local/state/toren-assistant/chats` (or under `$XDG_STATE_HOME`), readable by you only.
- Answers cannot load pictures or HTML, and only web links open.
- Nothing runs while the panel is closed, except that closing it during an answer waits until that answer finishes and is saved.

## Install

Toren Linux comes with it: **Super + Z**. Elsewhere, or to try a change:

    ./install.sh

Needs Rust, Quickshell, Hyprland, `curl`, `timeout`, and one of the AI tools. Grok needs bubblewrap too. `./install.sh remove` takes it away.

[MIT license](LICENSE)
