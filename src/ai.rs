//! The AI tools. Each runs once for each answer, in an empty folder, with all
//! of its own tools off: it can talk and nothing else.

use crate::{chats, models, own};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const SILENCE: Duration = Duration::from_secs(120);
/// A model on this computer is first read from the disk, and thinks slowly.
const SILENCE_HERE: Duration = Duration::from_secs(600);

const ROLE: &str = "You are Toren, the assistant in the desktop of this person's computer. \
It runs Toren Linux: Void Linux (packages with xbps, services with runit) with the Hyprland desktop. \
Good to know: \"sudo toren update\" updates Toren and all packages together (never plain xbps-install -Su); \
apps come from the Toren Store or xbps-install; settings are in the Settings app and the look in Toren Tweaks; \
Super+Space opens the launcher and Super+K shows all shortcuts; \"toren doctor\" checks for problems, \
\"toren storage\" shows what fills the disk, \"toren snapshot\" lists the snapshots made before updates and \"sudo toren rollback --system NAME\" with a restart goes back to one, and \"toren --help\" lists the rest. \
If you do not know how something works in Toren, say so. \
You talk in a small panel, so answer briefly and in plain words, in the language of the question; \
go into detail only when asked. Markdown is shown, but no tables and no pictures. \
You cannot see the screen, open apps, read files or go online. \
Never say that you did such a thing; say how the person can do it. \
But you can look at the hardware as it is right now: heat, fans, processor, memory, graphics, free space, battery, charger and the busiest programs. \
For that, write [[hardware]] as your whole answer and nothing else. That is no tool of yours but plain text; you then get the values and answer with them. \
Do it whenever the question needs such a value, instead of guessing or telling the person to look.";

/// What an AI writes to see the hardware.
pub const HARDWARE: &str = "[[hardware]]";

/// Lets an answer through as it comes, but not the word for the hardware.
#[derive(Default)]
pub struct Watch {
    held: String,
    pub asked: bool,
}

impl Watch {
    /// What can be shown now. The end is held back while it could become the word.
    pub fn pass(&mut self, text: &str) -> String {
        if self.asked {
            return String::new();
        }
        self.held.push_str(text);
        if let Some(at) = self.held.find(HARDWARE) {
            self.asked = true;
            return std::mem::take(&mut self.held)[..at].into();
        }
        let keep = (1..HARDWARE.len()).rev().find(|n| self.held.ends_with(&HARDWARE[..*n])).unwrap_or(0);
        let rest = self.held.split_off(self.held.len() - keep);
        std::mem::replace(&mut self.held, rest)
    }
    /// The answer ended: what was held back was only text.
    pub fn rest(&mut self) -> String {
        std::mem::take(&mut self.held)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Claude,
    OpenCode,
    Antigravity,
    Grok,
    Codex,
    Gemini,
    Copilot,
    Ollama,
    /// What the person connected: see own.rs.
    Own,
}

pub const TOOLS: [Tool; 9] = [
    Tool::Claude, Tool::OpenCode, Tool::Antigravity, Tool::Grok, Tool::Codex, Tool::Gemini, Tool::Copilot, Tool::Ollama,
    Tool::Own,
];

impl Tool {
    pub fn id(self) -> &'static str {
        self.program()
    }
    pub fn program(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::OpenCode => "opencode",
            Tool::Antigravity => "agy",
            Tool::Grok => "grok",
            Tool::Codex => "codex",
            Tool::Gemini => "gemini",
            Tool::Copilot => "copilot",
            Tool::Ollama => "ollama",
            Tool::Own => "own",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::OpenCode => "OpenCode",
            Tool::Antigravity => "Antigravity",
            Tool::Grok => "Grok",
            Tool::Codex => "Codex",
            Tool::Gemini => "Gemini CLI",
            Tool::Copilot => "Copilot",
            Tool::Ollama => "Ollama",
            Tool::Own => "Your own",
        }
    }
    /// Where its maker says how to install it.
    pub fn site(self) -> &'static str {
        match self {
            Tool::Claude => "https://code.claude.com/docs/en/setup",
            Tool::OpenCode => "https://opencode.ai/download",
            Tool::Antigravity => "https://antigravity.google/download",
            Tool::Grok => "https://x.ai/cli",
            Tool::Codex => "https://developers.openai.com/codex/cli",
            Tool::Gemini => "https://geminicli.com/docs/get-started/installation/",
            Tool::Copilot => "https://docs.github.com/en/copilot/how-tos/copilot-cli",
            Tool::Ollama => "https://ollama.com/download/linux",
            Tool::Own => "",
        }
    }
    pub fn here(self) -> bool {
        if self == Tool::Own {
            return !own::all().is_empty();
        }
        // Grok keeps some tools whatever it is told, so it only runs in a box
        find_program(self.program()).is_some() && (self != Tool::Grok || find_program("bwrap").is_some())
    }
}

/// A model of one of the tools, written `claude:haiku`.
pub struct Ai {
    pub tool: Tool,
    pub model: String,
}

impl Ai {
    pub fn name(&self) -> String {
        format!("{} · {}", self.maker(), models::name(self.tool, &self.model))
    }
    /// The tool, or the connection of the person.
    fn maker(&self) -> String {
        let own = (self.tool == Tool::Own).then(|| own::split(&self.model)).flatten();
        own.map_or_else(|| self.tool.name().into(), |(own, _)| own.name)
    }
    fn local(&self) -> bool {
        self.tool == Tool::Ollama || self.tool == Tool::Own && own::split(&self.model).is_some_and(|(o, _)| own::here(&o.address))
    }
}

pub struct Answer {
    pub text: String,
    pub stopped: bool,
    pub problem: Option<String>,
}

/// The AI tools install themselves into the home folder. A terminal looks there,
/// but the desktop that opens the panel may not. Called before any thread starts.
pub fn look_at_home() {
    let home = chats::home();
    let mut all: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let mut more: Vec<PathBuf> = [
        ".local/bin", "bin", ".opencode/bin", ".grok/bin", ".local/share/mise/shims", ".npm-global/bin", ".local/share/npm/bin",
        ".local/share/pnpm", ".bun/bin", ".volta/bin", ".cargo/bin", ".nix-profile/bin",
    ]
    .iter()
    .map(|d| home.join(d))
    .collect();
    // nvm has a folder for each version: the newest first
    let version = |p: &PathBuf| -> Vec<u32> {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        name.trim_start_matches('v').split('.').filter_map(|n| n.parse().ok()).collect()
    };
    let mut nvm: Vec<PathBuf> = std::fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    nvm.sort_by_key(|p| std::cmp::Reverse(version(p)));
    more.extend(nvm.into_iter().take(1).map(|p| p.join("bin")));
    // after what is there: nothing at home takes the place of a program of the system
    for dir in more {
        if dir.is_dir() && !all.contains(&dir) {
            all.push(dir);
        }
    }
    if let Ok(path) = std::env::join_paths(all) {
        std::env::set_var("PATH", path);
    }
}

pub fn find_program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(name)).find(|file| file.is_file())
}

pub fn find(id: &str) -> Option<Ai> {
    let (tool, model) = id.split_once(':')?;
    let tool = TOOLS.into_iter().find(|t| t.id() == tool && t.here())?;
    // it becomes an argument, and must not become an option
    let fine = |b: u8| b.is_ascii_alphanumeric() || b"._:/~@+-".contains(&b);
    (!model.is_empty() && !model.starts_with('-') && model.bytes().all(fine))
        .then(|| Ai { tool, model: model.into() })
}

fn command(ai: &Ai) -> Result<Command, String> {
    let model = ai.model.as_str();
    let mut c = Command::new(ai.tool.program());
    match ai.tool {
        Tool::Claude => {
            c.args([
                "-p", "--safe-mode", "--tools", "", "--strict-mcp-config", "--disable-slash-commands",
                "--no-session-persistence", "--permission-prompts", "none", "--model", model,
                "--output-format", "stream-json", "--include-partial-messages", "--verbose",
                "--system-prompt", ROLE,
            ]);
        }
        Tool::OpenCode => {
            let no = json!({"*": "deny"});
            let config = json!({
                "permission": no,
                "share": "disabled",
                "agent": {"toren": {"mode": "primary", "description": "Chat", "prompt": ROLE, "permission": no, "tools": {"*": false}}}
            });
            c.env("OPENCODE_CONFIG_CONTENT", config.to_string()).args([
                "run", "--standalone", "--archived", "--title", "Toren Assistant", "--format", "json",
                "--agent", "toren", "-m", model,
            ]);
        }
        Tool::Antigravity => {
            // it finds its sign-in through the session bus, so no box around this one
            let deny = ["command", "unsandboxed", "read_file", "write_file", "read_url", "execute_url", "mcp"]
                .map(|kind| format!("{kind}(*)"));
            c.args(["--no-server", "--disable-slash-commands", "--settings"])
                .arg(json!({"permissions": {"deny": deny}}).to_string())
                .args(["--model", model, "--input-format", "stream-json", "--output-format", "stream-json", "-p", ""]);
        }
        Tool::Grok => {
            c = boxed()?;
            c.args([
                "--prompt-file", "/dev/stdin", "--verbatim", "--rules", ROLE, "--tools", "TodoWrite", "--deny", "*",
                "--deny", "MCPTool(*)", "--permission-mode", "dontAsk", "--no-subagents", "--no-memory", "--no-plan",
                "--disable-web-search", "--no-auto-update", "--output-format", "stream-json",
                "--include-partial-messages", "-m", model,
            ]);
        }
        Tool::Codex => {
            // no settings of the person, so none of its connected services either
            c.args([
                "exec", "--ignore-user-config", "--ignore-rules", "--ephemeral", "--skip-git-repo-check", "--json",
                "--sandbox", "read-only", "--web-search", "disabled", "--no-subagents", "--no-read-memories",
                "-c", "approval_policy=\"never\"", "-c",
            ]);
            c.arg(format!("model_instructions_file={}", json!(role_file()?)));
            for feature in codex_off(&models::output(ai.tool, &["features", "list"]))? {
                c.args(["--disable", feature]);
            }
            c.args(["-m", model, "-"]);
        }
        Tool::Gemini => {
            // it takes its settings from the folder it runs in, once that is trusted
            let dir = folder(ai.tool)?;
            let settings = json!({
                "tools": {"core": []}, "skills": {"enabled": false}, "hooksConfig": {"enabled": false},
                "general": {"enableAutoUpdate": false}, "context": {"fileName": "NONE.md"}
            });
            chats::private_dir(dir.join(".gemini"))?;
            write(&dir.join(".gemini/settings.json"), &settings.to_string())?;
            let rules = chats::state().join("gemini.toml");
            write(&rules, "[[rule]]\ntoolName = \"*\"\ndecision = \"deny\"\npriority = 999\n")?;
            c.env("GEMINI_CLI_TRUST_WORKSPACE", "true").env("GEMINI_SYSTEM_MD", role_file()?);
            c.arg("--admin-policy").arg(rules).args([
                "--approval-mode", "default", "--extensions", "none", "--allowed-mcp-server-names", "none",
                "--output-format", "stream-json", "--model", model,
            ]);
        }
        Tool::Copilot => {
            c.args([
                "--available-tools=", "--disable-builtin-mcps", "--no-custom-instructions", "--no-ask-user",
                "--no-auto-update", "--no-color", "--output-format", "json", "--stream", "on", "--model", model,
            ]);
        }
        Tool::Ollama => {
            // a service on this computer, which has no tools to turn off
            c = Command::new("curl");
            c.args(["-q", "--silent", "--show-error", "--no-buffer", "--noproxy", "*"]);
            c.args(["--header", "Content-Type: application/json", "--data-binary", "@-"]);
            c.arg(format!("{}/api/chat", ollama(std::env::var("OLLAMA_HOST").ok())));
        }
        Tool::Own => c = own::asking(&own::split(model).ok_or("That connection is gone. Choose another AI below.")?.0),
    }
    Ok(c)
}

fn write(file: &Path, text: &str) -> Result<(), String> {
    std::fs::write(file, text).map_err(|e| format!("The AI could not be set up: {e}"))
}

fn role_file() -> Result<PathBuf, String> {
    let file = chats::private_dir(chats::state())?.join("role.md");
    write(&file, &format!("{ROLE}\nYour own tools are all off."))?;
    Ok(file)
}

/// Where a tool runs: a folder with nothing of the person in it.
fn folder(tool: Tool) -> Result<PathBuf, String> {
    chats::private_dir(chats::state().join(if tool == Tool::Gemini { "gemini" } else { "empty" }))
}

/// What Codex can do besides talking. It refuses to start when told to turn
/// off something its version does not have, so only what it lists is named.
fn codex_off(list: &str) -> Result<Vec<&'static str>, String> {
    const ALL: [&str; 17] = [
        "shell_tool", "unified_exec", "apps", "plugins", "hooks", "image_generation", "view_image", "browser_use",
        "computer_use", "tool_suggest", "sleep_tool", "goals", "multi_agent", "in_app_browser",
        "skill_mcp_dependency_install", "workspace_dependencies", "model_catalog_lookup",
    ];
    let has = |name: &str| list.lines().any(|l| l.split_whitespace().next() == Some(name) && !l.contains(" removed "));
    if !has("shell_tool") {
        return Err("This version of Codex has no way to turn its commands off, so it is not used here. Update Codex.".into());
    }
    Ok(ALL.into_iter().filter(|name| has(name)).collect())
}

/// Where Ollama listens, from the same variable it reads itself.
pub fn ollama(host: Option<String>) -> String {
    let host = host.unwrap_or_default();
    let (scheme, rest) = host.trim().trim_end_matches('/').split_once("://").unwrap_or(("http", host.trim()));
    let rest = rest.trim_end_matches('/');
    // these mean "every address" to the service and nothing to who calls it
    let rest = if rest.is_empty() { "127.0.0.1".into() } else { rest.replace("0.0.0.0", "127.0.0.1").replace("[::]", "[::1]") };
    let port = if rest.rsplit(']').next().is_some_and(|r| r.contains(':')) { "" } else { ":11434" };
    format!("{scheme}://{rest}{port}")
}

/// Grok in a box: the system to read, its own sign-in, and the internet. The
/// files of the person are not there, nor its hooks, its connections to other
/// services, or the service of a Grok that runs outside.
fn boxed() -> Result<Command, String> {
    let program = find_program("grok").and_then(|p| p.canonicalize().ok()).ok_or("Grok is not installed.")?;
    let home = chats::home();
    let grok = home.join(".grok");
    let settings = chats::private_dir(chats::state())?.join("grok.toml");
    std::fs::write(&settings, "[managed_mcps]\nenabled = false\ngateway_tools_enabled = false\n[workflows]\nenabled = false\n")
        .map_err(|e| format!("Grok could not be set up: {e}"))?;
    let inside = Path::new("/run/grok");
    let chat = Path::new("/run/chat");
    let mut c = Command::new("bwrap");
    c.args(["--ro-bind", "/usr", "/usr"]);
    for dir in ["/bin", "/sbin", "/lib", "/lib64"] {
        match std::fs::read_link(dir) {
            Ok(to) => c.arg("--symlink").arg(to).arg(dir),
            Err(_) => c.args(["--ro-bind-try", dir, dir]),
        };
    }
    for file in ["ssl", "ca-certificates", "pki", "resolv.conf", "hosts", "nsswitch.conf", "passwd", "localtime"] {
        let file = format!("/etc/{file}");
        c.args(["--ro-bind-try", &file, &file]);
    }
    c.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs"]).arg(&home);
    c.arg("--bind").arg(&grok).arg(&grok);
    for dir in ["hooks", "sessions", "agent-host"] {
        c.arg("--tmpfs").arg(grok.join(dir));
    }
    c.arg("--ro-bind").arg(&settings).arg(grok.join("config.toml"));
    c.arg("--ro-bind").arg(program).arg(inside);
    c.args(["--unshare-all", "--share-net", "--die-with-parent", "--new-session", "--clearenv"]);
    c.arg("--setenv").arg("HOME").arg(&home);
    c.args(["--setenv", "PATH", "/usr/bin:/bin", "--setenv", "LANG", "C.UTF-8", "--setenv", "TERM", "dumb"]);
    c.args(["--setenv", "GROK_WORKFLOWS", "0", "--setenv", "GROK_MANAGED_MCPS_ENABLED", "0"]);
    c.arg("--dir").arg(chat).arg("--chdir").arg(chat).arg("--").arg(inside);
    Ok(c)
}

/// What goes to the tool on stdin.
fn input(ai: &Ai, prompt: &str) -> String {
    // for those with no place of its own for the role
    let text = || format!("{ROLE}\nYour own tools are all off.\n\n{prompt}");
    match ai.tool {
        Tool::Antigravity => format!("{}\n", json!({"event": "user", "message": {"role": "user", "content": text()}})),
        Tool::Copilot => text(),
        // it would keep only the last 4096 tokens, which Toren's guide can fill
        Tool::Ollama => json!({"model": ai.model, "stream": true, "options": {"num_ctx": 8192}, "messages": [
            {"role": "system", "content": ROLE}, {"role": "user", "content": prompt}]}).to_string(),
        Tool::Own => json!({"model": own::split(&ai.model).map_or("", |(_, model)| model), "stream": true, "messages": [
            {"role": "system", "content": ROLE}, {"role": "user", "content": prompt}]}).to_string(),
        _ => prompt.into(),
    }
}

static CHILD: AtomicI32 = AtomicI32::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);

fn end_child(signal: i32) {
    let pid = CHILD.load(Ordering::SeqCst);
    if pid > 0 {
        // its whole group: OpenCode runs a server of its own
        unsafe { libc::kill(-pid, signal) };
    }
}

/// The panel stops an answer with SIGTERM. The tool ends, and what it said so
/// far is saved like any answer.
fn listen_for_stop() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        std::thread::spawn(move || {
            let mut got = 0;
            libc::sigwait(&set, &mut got);
            STOPPED.store(true, Ordering::SeqCst);
            end_child(libc::SIGTERM);
            std::thread::sleep(Duration::from_secs(2));
            end_child(libc::SIGKILL);
        });
    });
}

fn start(ai: &Ai, prompt: &str) -> Result<Child, String> {
    let dir = folder(ai.tool)?;
    let me = std::process::id() as i32;
    let mut c = command(ai)?;
    c.current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    unsafe {
        c.pre_exec(move || {
            // the signals this program waits for are blocked in it, not in the tool
            let mut none: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut none);
            libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
            // no tool goes on alone when this program is killed
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            if libc::getppid() != me {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    let mut child = c.spawn().map_err(|e| format!("{} did not start: {e}", ai.tool.name()))?;
    CHILD.store(child.id() as i32, Ordering::SeqCst);
    // on stdin and not as an argument, which every user of the computer can read
    let mut stdin = child.stdin.take().expect("piped");
    let prompt = input(ai, prompt);
    std::thread::spawn(move || stdin.write_all(prompt.as_bytes()));
    Ok(child)
}

enum Event {
    Text(String),
    Problem(String),
    Nothing,
}

fn read(tool: Tool, line: &str) -> Event {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Event::Nothing;
    };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    match (tool, v["type"].as_str().unwrap_or("")) {
        (Tool::Claude, "stream_event") if v["event"]["delta"]["type"] == "text_delta" => {
            Event::Text(text(&v["event"]["delta"]["text"]))
        }
        (Tool::Claude, "result") if v["is_error"] == true => Event::Problem(text(&v["result"])),
        // the whole message comes once more at the end, without a time
        (Tool::Grok, "assistant") if v["timestamp_ms"].is_number() => Event::Text(
            v["message"]["content"].as_array().into_iter().flatten().map(|part| text(&part["text"])).collect(),
        ),
        (Tool::Grok, "result") if v["is_error"] == true => Event::Problem(text(&v["result"])),
        (Tool::Antigravity, _) if v["step_update"]["step_type"] == "agent_response" => {
            Event::Text(text(&v["step_update"]["text_delta"]))
        }
        (Tool::Antigravity, _) if v["result"]["status"] == "ERROR" => Event::Problem(text(&v["result"]["error"])),
        (Tool::OpenCode, "text") => Event::Text(text(&v["part"]["text"])),
        (Tool::OpenCode, "error") => {
            let e = &v["error"];
            let said = [&e["message"], &e["data"]["message"], &e["name"]].into_iter().find(|m| m.is_string());
            Event::Problem(said.map_or("unknown error".into(), text))
        }
        (Tool::Codex, "item.completed") if v["item"]["type"] == "agent_message" => Event::Text(text(&v["item"]["text"])),
        // its other errors are ones it gets over, such as a lost connection
        (Tool::Codex, "turn.failed") => Event::Problem(text(&v["error"]["message"])),
        (Tool::Gemini, "message") if v["role"] == "assistant" => Event::Text(text(&v["content"])),
        (Tool::Gemini, "result") if v["status"] == "error" => Event::Problem(text(&v["error"]["message"])),
        (Tool::Copilot, "assistant.message_delta") => Event::Text(text(&v["data"]["deltaContent"])),
        (Tool::Copilot, "model.call_final_result") if v["data"]["result"] != "success" => {
            Event::Problem(text(&v["data"]["result"]))
        }
        (Tool::Ollama, _) if v["error"].is_string() => Event::Problem(text(&v["error"])),
        (Tool::Ollama, _) => Event::Text(text(&v["message"]["content"])),
        _ => Event::Nothing,
    }
}

/// An API answers in lines that start with "data:". Anything else is a
/// complaint, whose number comes at the very end.
fn read_own(line: &str, rest: &mut String) -> Event {
    let said = |v: &Value| {
        // Google puts it in a list
        let v = v.get(0).unwrap_or(v);
        let texts = [&v["error"]["message"], &v["error"], &v["message"], &v["detail"]];
        texts.into_iter().find_map(|t| t.as_str()).map(String::from)
    };
    if let Some(data) = line.strip_prefix("data:") {
        let v: Value = serde_json::from_str(data.trim()).unwrap_or_default();
        return match said(&v) {
            Some(problem) => Event::Problem(problem),
            None => Event::Text(v["choices"][0]["delta"]["content"].as_str().unwrap_or("").into()),
        };
    }
    if let Some(code) = line.strip_prefix("http:").and_then(|c| c.trim().parse::<u16>().ok()) {
        let v = serde_json::from_str(rest).unwrap_or_default();
        return match code {
            0 | 200..=299 => said(&v).map_or(Event::Nothing, Event::Problem),
            _ => Event::Problem(format!("{code} {}", said(&v).unwrap_or_default())),
        };
    }
    if rest.len() < 100_000 {
        rest.push_str(line);
        rest.push('\n');
    }
    Event::Nothing
}

/// What went wrong, for somebody who does not know the tools.
fn plain(ai: &Ai, said: &str) -> String {
    let low = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let tool = ai.maker();
    if ai.tool == Tool::Own {
        if has(&["failed to connect", "couldn't connect", "could not connect", "refused"]) && ai.local() {
            return format!("{tool} is not running. Start it and its server, then ask again.");
        }
        if low.starts_with("401") || low.starts_with("403") {
            return format!("{tool} did not accept your key. Connect it once more with a new one.");
        }
    }
    if ai.tool == Tool::Ollama && has(&["connect", "refused"]) {
        "Ollama is not running. Start it in a terminal with: ollama serve".into()
    } else if has(&["unexpected argument", "unknown option", "unknown argument", "unknown feature"]) {
        format!("This version of {tool} does not fit this panel. Update {tool} and Toren, then try again.")
    } else if ai.tool == Tool::OpenCode && has(&["free usage limit"]) {
        format!("OpenCode gives {} only to its own app, not to this panel. Choose another AI below.", models::name(ai.tool, &ai.model))
    } else if has(&["credit", "not included in", "payment", "402", "insufficient"]) {
        format!("{} costs extra in {tool}, and there is no credit left for it. Choose another AI below.", models::name(ai.tool, &ai.model))
    } else if has(&["limit", "quota", "429"]) {
        format!("The limit of {tool} is used up for now. Choose another AI below, or try again later.")
    } else if has(&["log in", "login", "logged in", "api key", "unauthorized", "authentic", "auth method", "401"]) {
        format!("You are not signed in to {tool}. Run {} in a terminal once and sign in.", ai.tool.program())
    } else if has(&["resolve", "enotfound", "econnrefused", "network", "connection error", "unable to connect", "fetch failed", "offline"]) {
        format!("{tool} cannot be reached. Is the internet on?")
    } else if has(&["overloaded", "529", "503"]) {
        format!("{tool} is very busy. Try again in a moment.")
    } else if said.trim().is_empty() {
        format!("{} gave no answer. Try again, or choose another AI below.", ai.name())
    } else {
        format!("{} had a problem: {}", ai.name(), said.trim().chars().take(300).collect::<String>())
    }
}

pub fn ask(ai: &Ai, prompt: &str, mut say: impl FnMut(&str)) -> Answer {
    listen_for_stop();
    let mut answer = Answer { text: String::new(), stopped: false, problem: None };
    let mut child = match start(ai, prompt) {
        Ok(child) => child,
        Err(problem) => {
            answer.problem = Some(problem);
            return answer;
        }
    };
    let stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let complaints = std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = stderr.read_to_end(&mut all);
        String::from_utf8_lossy(&all).into_owned()
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).split(b'\n') {
            let Ok(line) = line else { break };
            if tx.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                break;
            }
        }
    });
    let mut problem = None;
    let mut silent = false;
    let mut rest = String::new();
    let silence = if ai.local() { SILENCE_HERE } else { SILENCE };
    // where the part that is being said starts, and in how many pieces it came
    let (mut part, mut pieces) = (0, 0);
    loop {
        match rx.recv_timeout(silence) {
            Ok(line) => match if ai.tool == Tool::Own { read_own(&line, &mut rest) } else { read(ai.tool, &line) } {
                Event::Text(text) if !text.is_empty() => {
                    // Grok says a part once more in one piece when it is done with it
                    if ai.tool == Tool::Grok && pieces > 1 && answer.text[part..] == text {
                        pieces = 0;
                        continue;
                    }
                    if pieces == 0 && !answer.text.is_empty() {
                        say("\n\n");
                        answer.text.push_str("\n\n");
                        part = answer.text.len();
                    }
                    pieces += 1;
                    say(&text);
                    answer.text.push_str(&text);
                }
                Event::Problem(said) => problem = Some(said),
                _ => {}
            },
            Err(RecvTimeoutError::Timeout) => {
                silent = true;
                break;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if silent {
        end_child(libc::SIGKILL);
    }
    let ended = child.wait();
    // whatever it left running
    end_child(libc::SIGTERM);
    CHILD.store(0, Ordering::SeqCst);
    answer.stopped = STOPPED.load(Ordering::SeqCst);
    if answer.stopped {
        return answer;
    }
    if silent {
        answer.problem = Some(format!("{} took too long. Try again.", ai.name()));
    } else if let Some(said) = problem {
        answer.problem = Some(plain(ai, &said));
    } else if answer.text.trim().is_empty() || !ended.is_ok_and(|s| s.success()) {
        answer.problem = Some(plain(ai, &complaints.join().unwrap_or_default()));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(tool: Tool) -> Vec<String> {
        let c = command(&Ai { tool, model: "m".into() }).unwrap();
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }
    fn after<'a>(args: &'a [String], name: &str) -> Vec<&'a str> {
        args.windows(2).filter(|w| w[0] == name).map(|w| w[1].as_str()).collect()
    }

    #[test]
    fn claude_has_no_tools() {
        let a = args(Tool::Claude);
        assert_eq!(after(&a, "--tools"), [""]);
        assert!(a.iter().any(|a| a == "--safe-mode") && a.iter().any(|a| a == "--strict-mcp-config"));
    }

    #[test]
    fn opencode_denies_every_tool() {
        let c = command(&Ai { tool: Tool::OpenCode, model: "m".into() }).unwrap();
        let (_, config) = c.get_envs().find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT").unwrap();
        let v: Value = serde_json::from_str(&config.unwrap().to_string_lossy()).unwrap();
        assert_eq!(v["agent"]["toren"]["permission"]["*"], "deny");
        assert!(!args(Tool::OpenCode).iter().any(|a| a == "--auto"));
    }

    #[test]
    fn antigravity_denies_commands_and_files() {
        let a = args(Tool::Antigravity);
        for kind in ["command(*)", "unsandboxed(*)", "read_file(*)", "write_file(*)", "mcp(*)"] {
            assert!(after(&a, "--settings")[0].contains(kind), "{kind}");
        }
        assert!(!a.iter().any(|a| a.contains("skip-permissions")));
    }

    #[test]
    fn codex_can_run_nothing() {
        let list = "shell_tool   stable  true\nview_image  stable  true\ngoals  removed  false\nnew_thing stable true\n";
        assert_eq!(codex_off(list).unwrap(), ["shell_tool", "view_image"]);
        assert!(codex_off("apps stable true\n").is_err() && codex_off("").is_err());
    }

    #[test]
    fn copilot_and_gemini_have_no_tools() {
        assert!(args(Tool::Copilot).contains(&"--available-tools=".to_string()));
        let a = args(Tool::Gemini);
        assert!(!after(&a, "--admin-policy").is_empty() && after(&a, "--allowed-mcp-server-names") == ["none"]);
        for tool in [Tool::Copilot, Tool::Gemini] {
            assert!(!args(tool).iter().any(|a| a.contains("yolo") || a.contains("allow-all")));
        }
    }

    #[test]
    fn ollama_is_found_where_it_listens() {
        for (host, wanted) in [("", "http://127.0.0.1:11434"), ("0.0.0.0", "http://127.0.0.1:11434"),
            ("0.0.0.0:99", "http://127.0.0.1:99"), ("https://box.lan:1/", "https://box.lan:1"), ("[::1]", "http://[::1]:11434")] {
            assert_eq!(ollama(Some(host.into())), wanted);
        }
    }

    #[test]
    fn an_api_is_understood() {
        let heard = |lines: &[&str]| {
            let (mut rest, mut out) = (String::new(), String::new());
            for line in lines {
                match read_own(line, &mut rest) {
                    Event::Text(t) => out.push_str(&t),
                    Event::Problem(p) => out.push_str(&format!("!{p}")),
                    Event::Nothing => {}
                }
            }
            out
        };
        let say = r#"data: {"choices":[{"delta":{"content":"Hi"}}]}"#;
        assert_eq!(heard(&[": OPENROUTER PROCESSING", "", say, r#"data: {"choices":[{"delta":{"reasoning_content":"hm","content":null}}]}"#, "data: [DONE]", "http:200"]), "Hi");
        assert_eq!(heard(&["{", r#""error": {"message": "No such model"}"#, "}", "http:404"]), "!404 No such model");
        assert_eq!(heard(&[r#"[{"error": {"message": "Bad key"}}]"#, "http:400"]), "!400 Bad key");
        assert_eq!(heard(&[say, r#"data: {"error":{"message":"Overloaded"}}"#]), "Hi!Overloaded");
        assert_eq!(heard(&["<html>", "http:502"]), "!502 ");
    }

    #[test]
    fn the_word_for_the_hardware_is_never_shown() {
        let hear = |parts: &[&str]| {
            let mut w = Watch::default();
            let mut shown: String = parts.iter().map(|p| w.pass(p)).collect();
            shown += &w.rest();
            (shown, w.asked)
        };
        assert_eq!(hear(&["[[hard", "ware]]"]), ("".into(), true));
        assert_eq!(hear(&["Let me look.\n[", "[hardware]] and more", "x"]), ("Let me look.\n".into(), true));
        assert_eq!(hear(&["a [", "[b]] [[hard"]), ("a [[b]] [[hard".into(), false));
        assert_eq!(hear(&["ज[[", "ज"]), ("ज[[ज".into(), false));
    }

    #[test]
    fn an_id_is_a_model_and_never_an_option() {
        for bad in ["claude", "claude:", "claude:--tools", "claude:a b", "nothing:x", "claude:a\nb"] {
            assert!(find(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn problems_are_said_plainly() {
        let ai = Ai { tool: Tool::Grok, model: "claude-sonnet-5-6".into() };
        let cases = [("Free usage limit reached.", "used up"), ("Not logged in · Please run /login", "not signed in"),
            ("Claude Sonnet 5.6 is not included in your weekly usage: Buy credits", "costs extra in Grok"),
            ("Error: authentication required. Run 'agy' to log in", "not signed in"),
            ("getaddrinfo ENOTFOUND api", "internet"), ("", "no answer"), ("odd thing", "odd thing")];
        for (said, wanted) in cases {
            assert!(plain(&ai, said).contains(wanted), "{said}");
        }
    }
}
