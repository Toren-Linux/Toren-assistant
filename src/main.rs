//! The part of Toren Assistant that talks to the AI tools. The panel runs it
//! for everything: one JSON object per line comes out.

mod ai;
mod chats;
mod models;
mod skills;

use serde_json::{json, Value};
use std::io::{Read, Write};

const HELP: &str = "toren-assistant: chat with the AI tools on this computer

  toren-assistant                     Open the panel, or close it
  toren-assistant ais [new]           The AIs that can be used, as last seen or asked anew
  toren-assistant ask AI [CHAT]       Ask what comes in on stdin, in a new chat or in CHAT.
                                      AI is a tool and its model, such as claude:haiku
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
        ["ask", ai] => ask(ai, None),
        ["ask", ai, chat] => ask(ai, Some(chat)),
        ["guide"] => {
            let mut question = String::new();
            let _ = std::io::stdin().take(200_000).read_to_string(&mut question);
            print!("{}", skills::about(&question, ""));
            Ok(())
        }
        ["chats"] => {
            emit(json!(chats::list()));
            Ok(())
        }
        ["chat", id] => chats::load(id).map(emit),
        ["delete", id] => chats::delete(id),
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

    let answer = ai::ask(&ai, &chats::prompt(&chat), |text| {
        emit(json!({"type": "delta", "text": text}))
    });
    if !answer.text.trim().is_empty() {
        let mut message = json!({"role": "ai", "text": answer.text, "ai": ai.name()});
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

/// The panel runs only while it is open, so an unused assistant costs no memory.
fn open() -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let panel = panel().ok_or("The panel is not installed.")?;
    let told = Command::new("quickshell")
        .args(["ipc", "-p", &panel, "call", "assistant", "toggle"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if told.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    let me = std::env::current_exe().unwrap_or_else(|_| "toren-assistant".into());
    let problem = Command::new("quickshell")
        .args(["-p", &panel])
        .env("TOREN_ASSISTANT", me)
        .exec();
    Err(format!("The panel did not start: {problem}"))
}

fn panel() -> Option<String> {
    let mut places = Vec::new();
    if let Some(dir) = std::env::var_os("TOREN_ASSISTANT_PANEL") {
        places.push(std::path::PathBuf::from(dir));
    }
    places.push(chats::home().join(".local/share/toren-assistant/panel"));
    places.push("/usr/share/toren-assistant/panel".into());
    places
        .into_iter()
        .map(|dir| dir.join("shell.qml"))
        .find(|file| file.is_file())
        .map(|file| file.to_string_lossy().into_owned())
}
