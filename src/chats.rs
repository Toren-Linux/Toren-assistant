//! Chats, one file each, readable by this person only.

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// What an AI gets to see of a long chat, in bytes. The newest part counts.
const REMEMBERED: usize = 48_000;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

pub fn state() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/state"))
        .join("toren-assistant")
}

pub fn private_dir(dir: PathBuf) -> Result<PathBuf, String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    Ok(dir)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn file(id: &str) -> Result<PathBuf, String> {
    // the id becomes a file name
    if id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("There is no such chat.".into());
    }
    Ok(state().join("chats").join(format!("{id}.json")))
}

pub fn new(question: &str) -> Value {
    let line = question.lines().next().unwrap_or("").trim();
    let mut title: String = line.chars().take(60).collect();
    if title.len() < line.len() {
        title.push('…');
    }
    json!({"type": "chat", "id": now().to_string(), "title": title, "time": 0, "messages": []})
}

pub fn load(id: &str) -> Result<Value, String> {
    let text = fs::read_to_string(file(id)?).map_err(|_| "That chat is gone.")?;
    let chat: Value = serde_json::from_str(&text).map_err(|_| "That chat is damaged.")?;
    if !chat["messages"].is_array() || chat["id"] != id {
        return Err("That chat is damaged.".into());
    }
    Ok(chat)
}

pub fn add(chat: &mut Value, message: Value) -> Result<(), String> {
    chat["time"] = json!(now());
    if let Some(messages) = chat["messages"].as_array_mut() {
        messages.push(message);
    }
    let path = file(chat["id"].as_str().unwrap_or(""))?;
    private_dir(state().join("chats"))?;
    // whole or not at all, also when the power goes
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let written = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&part)
        .and_then(|mut f| f.write_all(chat.to_string().as_bytes()))
        .and_then(|()| fs::rename(&part, &path));
    written.map_err(|e| format!("The chat could not be saved: {e}"))
}

pub fn delete(id: &str) -> Result<(), String> {
    fs::remove_file(file(id)?).map_err(|_| "That chat is gone.".into())
}

pub fn list() -> Vec<Value> {
    let mut all: Vec<Value> = fs::read_dir(state().join("chats"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| load(e.file_name().to_str()?.strip_suffix(".json")?).ok())
        .map(|c| json!({"id": c["id"], "title": c["title"], "time": c["time"]}))
        .collect();
    all.sort_by_key(|c| std::cmp::Reverse(c["time"].as_u64()));
    all
}

/// The chat as one message. The AI tools could remember it themselves, but then
/// another AI could not go on with it, and each would keep a copy of its own.
pub fn prompt(chat: &Value) -> String {
    let messages: Vec<&Value> = chat["messages"].as_array().into_iter().flatten().filter(|m| m["role"] != "error").collect();
    let Some((question, before)) = messages.split_last() else {
        return String::new();
    };
    let question = question["text"].as_str().unwrap_or("");
    let asked = before.iter().rev().find(|m| m["role"] == "user");
    let guide = crate::skills::about(question, asked.and_then(|m| m["text"].as_str()).unwrap_or(""));
    let mut kept = Vec::new();
    let mut size = 0;
    for m in before.iter().rev() {
        let text = m["text"].as_str().unwrap_or("");
        size += text.len();
        if size > REMEMBERED {
            break;
        }
        kept.push(format!("{}: {text}", if m["role"] == "user" { "Me" } else { "You" }));
    }
    if kept.is_empty() {
        return format!("{guide}My message:\n{question}");
    }
    kept.reverse();
    format!("{guide}Our chat so far:\n\n{}\n\nMy new message, which you answer now:\n{question}", kept.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_leave_the_folder() {
        for id in ["", "../x", "1/2", "a", "123456789012345678901"] {
            assert!(file(id).is_err(), "{id}");
        }
        assert!(file("1798311699349").is_ok());
    }

    #[test]
    fn a_long_chat_keeps_its_newest_part() {
        let mut chat = new("one");
        let old = "x".repeat(REMEMBERED);
        chat["messages"] = json!([
            {"role": "user", "text": old}, {"role": "ai", "text": "newer"}, {"role": "user", "text": "last"}
        ]);
        let p = prompt(&chat);
        assert!(p.contains("You: newer") && p.ends_with("last") && !p.contains("xxx"));
    }

    #[test]
    fn a_first_message_is_never_a_command_of_the_tool() {
        let mut chat = new("/clear");
        chat["messages"] = json!([{"role": "user", "text": "/clear"}]);
        assert!(!prompt(&chat).starts_with('/'));
    }

    #[test]
    fn a_title_is_short_in_any_language() {
        let title = new(&"नमस्ते ".repeat(30))["title"].as_str().unwrap().to_string();
        assert!(title.chars().count() == 61 && title.ends_with('…'));
    }
}
