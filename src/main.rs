//! The part of Toren Assistant that talks to the AI tools. The panel runs it
//! for everything: one JSON object per line comes out.

mod ai;
mod chats;
mod hardware;
mod models;
mod own;
mod rpc;
mod skills;
mod usage;

use serde_json::{json, Value};
use std::io::{Read, Write};

const HELP: &str = "toren-assistant: chat with the AI tools on this computer

  toren-assistant                     Open the panel, or close it
  toren-assistant ais [new]           The AIs that can be used, as last seen or asked anew
  toren-assistant usage [new]         How much of each AI is left, as last seen or asked anew
  toren-assistant ask AI [CHAT]       Ask what comes in on stdin, in a new chat or in CHAT.
                                      AI is a tool and its model, such as claude:haiku
  toren-assistant tools               The AI tools this works with, and which are installed
  toren-assistant connect             Connect an API or a local AI, given on stdin as JSON
                                      with name, address and key
  toren-assistant connections         What is connected, without the keys
  toren-assistant disconnect ID       Remove one and its key
  toren-assistant hardware            How the computer is doing, as an AI gets it when it asks
  toren-assistant guide               The parts of Toren's guide for the question on stdin
  toren-assistant chats               The saved chats, newest first
  toren-assistant chat CHAT           One saved chat
  toren-assistant delete CHAT         Delete it";

pub fn emit(value: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn main() {
    ai::look_at_home();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] | ["open"] => open(),
        ["ais"] => {
            emit(models::saved());
            Ok(())
        }
        ["ais", "new"] => {
            emit(models::ask_all());
            Ok(())
        }
        ["usage"] => {
            emit(usage::saved());
            Ok(())
        }
        ["usage", "new"] => {
            emit(usage::ask_all());
            Ok(())
        }
        ["ask", ai] => ask(ai, None),
        ["ask", ai, chat] => ask(ai, Some(chat)),
        ["guide"] => {
            let mut question = String::new();
            let _ = std::io::stdin().take(200_000).read_to_string(&mut question);
            print!("{}", skills::about(&question, ""));
            Ok(())
        }
        ["hardware"] => {
            println!("{}", hardware::status());
            Ok(())
        }
        ["tools"] => {
            let all = ai::TOOLS.into_iter().filter(|t| *t != ai::Tool::Own);
            emit(all.map(|t| json!({"name": t.name(), "here": t.here(), "site": t.site()})).collect());
            Ok(())
        }
        ["connect"] => own::connect().map(emit),
        ["connections"] => {
            emit(own::list());
            Ok(())
        }
        ["disconnect", id] => own::disconnect(id),
        ["chats"] => {
            emit(json!(chats::list()));
            Ok(())
        }
        ["chat", id] => chats::load(id).map(emit),
        ["delete", id] => chats::delete(id),
        ["--version"] => {
            println!("toren-assistant {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => {
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(problem) = result {
        emit(json!({"type": "error", "text": problem}));
        std::process::exit(1);
    }
}

fn ask(ai: &str, chat: Option<&str>) -> Result<(), String> {
    let ai = ai::find(ai).ok_or("That AI is not on this computer.")?;
    let mut question = String::new();
    std::io::stdin()
        .take(200_000)
        .read_to_string(&mut question)
        .map_err(|_| "The question could not be read.")?;
    let question = question.trim();
    if question.is_empty() {
        return Err("There is no question.".into());
    }
    let mut chat = match chat {
        Some(id) => chats::load(id)?,
        None => chats::new(question),
    };
    chats::add(&mut chat, json!({"role": "user", "text": question}))?;
    emit(json!({"type": "start", "chat": chat["id"]}));

    let prompt = chats::prompt(&chat);
    let (mut answer, looked) = listen(&ai, &prompt);
    if looked && !answer.stopped && answer.problem.is_none() {
        emit(json!({"type": "hardware"}));
        let status = hardware::status();
        let prompt = format!("{prompt}\n\nThis is how my computer is doing right now:\n<hardware>\n{status}\n</hardware>\nAnswer my message with it now.");
        answer = listen(&ai, &prompt).0;
    }
    if !answer.text.trim().is_empty() {
        let mut message = json!({"role": "ai", "text": answer.text, "ai": ai.name()});
        if looked {
            message["looked"] = json!(true);
        }
        if answer.stopped || answer.problem.is_some() {
            message["stopped"] = json!(true);
        }
        chats::add(&mut chat, message)?;
    }
    // a question without an answer says why, also when the chat is opened again
    let why = answer.problem.clone().or_else(|| (answer.stopped && answer.text.trim().is_empty()).then(|| "Stopped.".into()));
    if let Some(why) = why {
        chats::add(&mut chat, json!({"role": "error", "text": why}))?;
    }
    if let Some(problem) = answer.problem {
        return Err(problem);
    }
    emit(json!({"type": "done", "stopped": answer.stopped}));
    Ok(())
}

/// Asks and passes the answer on. Says too whether the AI wants to see the hardware.
fn listen(ai: &ai::Ai, prompt: &str) -> (ai::Answer, bool) {
    let mut watch = ai::Watch::default();
    let mut shown = String::new();
    let mut say = |text: String| {
        if !text.is_empty() {
            emit(json!({"type": "delta", "text": text}));
            shown.push_str(&text);
        }
    };
    let mut answer = ai::ask(ai, prompt, |text| say(watch.pass(text)));
    say(watch.rest());
    answer.text = shown;
    (answer, watch.asked)
}

/// The panel is part of the program, so that the two always fit together.
const PANEL: [(&str, &str); 10] = [
    ("Chat.qml", include_str!("../panel/Chat.qml")),
    ("Clip.qml", include_str!("../panel/Clip.qml")),
    ("Connect.qml", include_str!("../panel/Connect.qml")),
    ("Icon.qml", include_str!("../panel/Icon.qml")),
    ("Look.qml", include_str!("../panel/Look.qml")),
    ("Message.qml", include_str!("../panel/Message.qml")),
    ("Orb.qml", include_str!("../panel/Orb.qml")),
    ("Limits.qml", include_str!("../panel/Limits.qml")),
    ("parts.js", include_str!("../panel/parts.js")),
    ("shell.qml", include_str!("../panel/shell.qml")),
];

/// Toren's check for virtual machines, which need software rendering.
const START: &str = r#"env=/usr/share/toren/session/toren-graphics-env; [ ! -r "$env" ] || . "$env"; exec quickshell -p "$1""#;

/// The panel runs only while it is open, so an unused assistant costs no memory.
fn open() -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map_or_else(chats::state, |p| p.join("toren-assistant"))
        .join("panel");
    let file = dir.join("shell.qml");
    let told = Command::new("quickshell")
        .args(["ipc", "-p"])
        .arg(&file)
        .args(["call", "assistant", "toggle"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if told.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    chats::private_dir(dir.clone())?;
    for (name, text) in PANEL {
        std::fs::write(dir.join(name), text).map_err(|e| format!("The panel could not be set up: {e}"))?;
    }
    let me = std::env::current_exe().unwrap_or_else(|_| "toren-assistant".into());
    let problem = Command::new("sh").args(["-c", START, "sh"]).arg(&file).env("TOREN_ASSISTANT", me).exec();
    Err(format!("The panel did not start: {problem}"))
}
