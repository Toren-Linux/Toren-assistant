//! The AI tools. Each runs once for each answer, in an empty folder, with all
//! of its own tools off: it can talk and nothing else.

use crate::{chats, models};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const SILENCE: Duration = Duration::from_secs(120);

const ROLE: &str = "You are Toren, the assistant in the desktop of this person's computer. \
It runs Toren Linux: Void Linux (packages with xbps, services with runit) with the Hyprland desktop. \
Good to know: \"sudo toren update\" updates Toren and all packages together (never plain xbps-install -Su); \
apps come from the Toren Store or xbps-install; settings are in the Settings app and the look in Toren Tweaks; \
Super+Space opens the launcher and Super+K shows all shortcuts; \"toren doctor\" checks for problems, \
\"toren storage\" shows what fills the disk, \"toren snapshot\" lists the snapshots made before updates and \"sudo toren rollback --system NAME\" with a restart goes back to one, and \"toren --help\" lists the rest. \
If you do not know how something works in Toren, say so. \
You talk in a small panel, so answer briefly and in plain words, in the language of the question; \
go into detail only when asked. Markdown is shown, but no tables and no pictures. \
You can only talk for now: you cannot see the screen, open apps, read files or go online. \
Never say that you did such a thing; say how the person can do it.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Claude,
    OpenCode,
    Antigravity,
    Grok,
}

pub const TOOLS: [Tool; 4] = [Tool::Claude, Tool::OpenCode, Tool::Antigravity, Tool::Grok];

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
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::OpenCode => "OpenCode",
            Tool::Antigravity => "Antigravity",
            Tool::Grok => "Grok",
        }
    }
    pub fn here(self) -> bool {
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
        format!("{} · {}", self.tool.name(), models::name(self.tool, &self.model))
    }
}

pub struct Answer {
    pub text: String,
    pub stopped: bool,
    pub problem: Option<String>,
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
    }
    Ok(c)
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
fn input(tool: Tool, prompt: &str) -> String {
    if tool != Tool::Antigravity {
        return prompt.into();
    }
    // it has no place of its own for the role
    let text = format!("{ROLE}\nUse none of your tools: they are all off.\n\n{prompt}");
    format!("{}\n", json!({"event": "user", "message": {"role": "user", "content": text}}))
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
    unsafe {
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
    }
}

fn start(ai: &Ai, prompt: &str) -> Result<Child, String> {
    let dir = chats::private_dir(chats::state().join("empty"))?;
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
    let prompt = input(ai.tool, prompt);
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
        _ => Event::Nothing,
    }
}

/// What went wrong, for somebody who does not know the tools.
fn plain(ai: &Ai, said: &str) -> String {
    let low = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let tool = ai.tool.name();
    if ai.tool == Tool::OpenCode && has(&["free usage limit"]) {
        format!("OpenCode gives {} only to its own app, not to this panel. Choose another AI below.", models::name(ai.tool, &ai.model))
    } else if has(&["credit", "not included in", "payment", "402", "insufficient"]) {
        format!("{} costs extra in {tool}, and there is no credit left for it. Choose another AI below.", models::name(ai.tool, &ai.model))
    } else if has(&["limit", "quota", "429"]) {
        format!("The limit of {tool} is used up for now. Choose another AI below, or try again later.")
    } else if has(&["log in", "login", "logged in", "api key", "unauthorized", "authentic", "401"]) {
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
    // where the part that is being said starts, and in how many pieces it came
    let (mut part, mut pieces) = (0, 0);
    loop {
        match rx.recv_timeout(SILENCE) {
            Ok(line) => match read(ai.tool, &line) {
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
