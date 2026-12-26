//! The AI tools. Each runs once for each answer, in an empty folder, with all
//! of its own tools off: it can talk and nothing else.

use crate::chats;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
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
\"toren storage\" shows what fills the disk, \"toren rollback\" undoes an update, and \"toren --help\" lists the rest. \
If you do not know how something works in Toren, say so. \
You talk in a small panel, so answer briefly and in plain words, in the language of the question; \
go into detail only when asked. Markdown is shown, but no tables and no pictures. \
You can only talk for now: you cannot see the screen, open apps, read files or go online. \
Never say that you did such a thing; say how the person can do it.";

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Claude,
    OpenCode,
}

#[derive(Clone, Copy)]
pub struct Ai {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    tool: Tool,
    model: &'static str,
}

/// OpenCode's are its own free ones: a model of another account can cost money.
const ALL: [Ai; 4] = [
    Ai { id: "claude-fast", name: "Claude Haiku", note: "Quick answers", tool: Tool::Claude, model: "haiku" },
    Ai { id: "claude-smart", name: "Claude Sonnet", note: "Harder questions, uses more of your limit", tool: Tool::Claude, model: "sonnet" },
    Ai { id: "opencode-deepseek", name: "DeepSeek Flash", note: "Free with OpenCode", tool: Tool::OpenCode, model: "opencode/deepseek-v4.1-flash-free" },
    Ai { id: "opencode-pickle", name: "Big Pickle", note: "Free with OpenCode", tool: Tool::OpenCode, model: "opencode/big-pickle" },
];

pub struct Answer {
    pub text: String,
    pub stopped: bool,
    pub problem: Option<String>,
}

fn program(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "claude",
        Tool::OpenCode => "opencode",
    }
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

pub fn find(id: &str) -> Option<Ai> {
    ALL.into_iter().find(|ai| ai.id == id && on_path(program(ai.tool)))
}

pub fn installed() -> Vec<Value> {
    ALL.iter()
        .filter(|ai| on_path(program(ai.tool)))
        .map(|ai| json!({"id": ai.id, "name": ai.name, "note": ai.note}))
        .collect()
}

fn command(ai: &Ai) -> Command {
    let mut c = Command::new(program(ai.tool));
    match ai.tool {
        Tool::Claude => c.args([
            "-p", "--safe-mode", "--tools", "", "--strict-mcp-config", "--disable-slash-commands",
            "--no-session-persistence", "--permission-prompts", "none", "--model", ai.model,
            "--output-format", "stream-json", "--include-partial-messages", "--verbose",
            "--system-prompt", ROLE,
        ]),
        Tool::OpenCode => {
            let no = json!({"*": "deny"});
            let config = json!({
                "permission": no,
                "share": "disabled",
                "agent": {"toren": {"mode": "primary", "description": "Chat", "prompt": ROLE, "permission": no, "tools": {"*": false}}}
            });
            c.env("OPENCODE_CONFIG_CONTENT", config.to_string()).args([
                "run", "--standalone", "--archived", "--title", "Toren Assistant", "--format", "json",
                "--agent", "toren", "-m", ai.model,
            ])
        }
    };
    c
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
    let mut c = command(ai);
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
    let mut child = c.spawn().map_err(|e| format!("{} did not start: {e}", ai.name))?;
    CHILD.store(child.id() as i32, Ordering::SeqCst);
    // on stdin and not as an argument, which every user of the computer can read
    let mut stdin = child.stdin.take().expect("piped");
    let prompt = prompt.to_string();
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
    let tool = if ai.tool == Tool::Claude { "Claude" } else { "OpenCode" };
    if has(&["limit", "quota", "429"]) {
        format!("The limit of {tool} is used up for now. Choose another AI below, or try again later.")
    } else if has(&["log in", "login", "logged in", "api key", "unauthorized", "authenticat", "401"]) {
        format!("You are not signed in to {tool}. Run {} in a terminal once and sign in.", program(ai.tool))
    } else if has(&["resolve", "enotfound", "econnrefused", "network", "connection error", "unable to connect", "fetch failed", "offline"]) {
        format!("{tool} cannot be reached. Is the internet on?")
    } else if has(&["overloaded", "529", "503"]) {
        format!("{tool} is very busy. Try again in a moment.")
    } else if said.trim().is_empty() {
        format!("{} gave no answer. Try again, or choose another AI below.", ai.name)
    } else {
        format!("{} had a problem: {}", ai.name, said.trim().chars().take(300).collect::<String>())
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
    loop {
        match rx.recv_timeout(SILENCE) {
            Ok(line) => match read(ai.tool, &line) {
                Event::Text(text) if !text.is_empty() => {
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
        answer.problem = Some(format!("{} took too long. Try again.", ai.name));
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

    #[test]
    fn no_tool_of_an_ai_is_on() {
        for ai in ALL {
            let c = command(&ai);
            let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy()).collect();
            match ai.tool {
                Tool::Claude => {
                    let at = args.iter().position(|a| a == "--tools").unwrap();
                    assert_eq!(args[at + 1], "");
                    assert!(args.iter().any(|a| a == "--safe-mode") && args.iter().any(|a| a == "--strict-mcp-config"));
                }
                Tool::OpenCode => {
                    let (_, config) = c.get_envs().find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT").unwrap();
                    let v: Value = serde_json::from_str(&config.unwrap().to_string_lossy()).unwrap();
                    assert_eq!(v["agent"]["toren"]["permission"]["*"], "deny");
                    assert!(!args.iter().any(|a| a == "--auto"));
                    assert!(ai.model.starts_with("opencode/"), "{} can cost money", ai.model);
                }
            }
        }
    }

    #[test]
    fn problems_are_said_plainly() {
        let cases = [("Free usage limit reached.", "used up"), ("Not logged in · Please run /login", "not signed in"),
            ("getaddrinfo ENOTFOUND api", "internet"), ("", "no answer"), ("odd thing", "odd thing")];
        for (said, wanted) in cases {
            assert!(plain(&ALL[0], said).contains(wanted), "{said}");
        }
    }
}
