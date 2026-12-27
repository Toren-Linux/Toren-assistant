//! Which models the AI tools offer. Asking them takes seconds, so the last
//! answer is kept and shown at once.

use crate::ai::{Tool, TOOLS};
use crate::{chats, own};
use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 60 * 60;

/// Claude Code cannot list its models. These names always mean the newest one.
const CLAUDE: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn free(model: &str) -> bool {
    model.ends_with(":free")
}

/// OpenCode gives its own free models away for work in OpenCode. It refuses
/// them when the tools are off, which they always are here.
fn elsewhere(model: &str) -> bool {
    model.starts_with("opencode/") && (model.ends_with("-free") || model.ends_with("/big-pickle"))
}

/// `openrouter/z-ai/glm-5.2:free` is "Glm 5.2".
pub fn name(tool: Tool, model: &str) -> String {
    if tool == Tool::Claude {
        return capital(model);
    }
    let last = model.rsplit('/').next().unwrap_or(model);
    let last = last.strip_suffix("-free").unwrap_or(last).replace(":free", "").replace(':', " ");
    let mut out = String::new();
    let mut number = false;
    for word in last.trim_start_matches('~').split(['-', ' ', '_']).filter(|w| !w.is_empty()) {
        // claude-opus-5-6 is version 5.6; longer numbers are dates and sizes
        let small = word.len() <= 2 && word.bytes().all(|b| b.is_ascii_digit());
        if !out.is_empty() {
            out.push(if small && number { '.' } else { ' ' });
        }
        number = small;
        match word {
            "gpt" | "glm" | "ai" | "vl" | "oss" => out.push_str(&word.to_uppercase()),
            _ => out.push_str(&capital(word)),
        }
    }
    if out.is_empty() { model.into() } else { out }
}

pub fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

fn note(tool: Tool, model: &str) -> &'static str {
    match tool {
        Tool::Claude => match model {
            "haiku" => "Quickest",
            "sonnet" => "Harder questions",
            _ => "Uses the most of your limit",
        },
        Tool::OpenCode if free(model) => "Free",
        Tool::OpenCode if elsewhere(model) => "Only in OpenCode itself",
        Tool::OpenCode if model.starts_with("openrouter/") => "Uses OpenRouter credit",
        Tool::Grok if !model.starts_with("grok") && !model.starts_with("composer") => "May need Grok credit",
        Tool::Ollama if model.ends_with("cloud") => "Online, needs an Ollama account",
        Tool::Ollama => "On this laptop",
        _ => "",
    }
}

fn entry(tool: Tool, model: &str, name: &str) -> Value {
    json!({"id": format!("{}:{model}", tool.id()), "tool": tool.name(), "name": name, "note": note(tool, model)})
}

fn run(tool: Tool, args: &[&str]) -> Option<std::process::Output> {
    let dir = chats::private_dir(chats::state().join("empty")).ok()?;
    Command::new("timeout").args(["20", tool.program()]).args(args).current_dir(dir).stdin(Stdio::null()).output().ok()
}

pub fn output(tool: Tool, args: &[&str]) -> String {
    run(tool, args).map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Its answer, or else its complaint.
pub fn said(tool: Tool, args: &[&str]) -> String {
    run(tool, args).map_or(String::new(), |o| {
        String::from_utf8_lossy(if o.stdout.is_empty() { &o.stderr } else { &o.stdout }).into_owned()
    })
}

fn offered(tool: Tool) -> Vec<Value> {
    match tool {
        Tool::Claude => CLAUDE.iter().map(|m| entry(tool, m, &name(tool, m))).collect(),
        Tool::OpenCode => {
            let text = output(tool, &["models", "--standalone"]);
            let mut all: Vec<&str> = text.lines().map(str::trim).filter(|l| l.contains('/') && !l.contains(' ')).collect();
            all.sort_by_key(|m| (elsewhere(m), !free(m), !m.starts_with("opencode/")));
            all.iter().map(|m| entry(tool, m, &name(tool, m))).collect()
        }
        Tool::Antigravity => output(tool, &["models"])
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(id, name)| entry(tool, id.trim(), name.trim()))
            .collect(),
        Tool::Grok => {
            let text = output(tool, &["models"]);
            let mut all: Vec<&str> = text
                .lines()
                .filter_map(|l| l.trim().strip_prefix("- ").or(l.trim().strip_prefix("* ")))
                .filter_map(|l| l.split_whitespace().next())
                .filter(|m| *m != "default")
                .collect();
            all.sort_by_key(|m| !note(tool, m).is_empty());
            all.iter().map(|m| entry(tool, m, &name(tool, m))).collect()
        }
        Tool::Codex => {
            let all: Value = serde_json::from_str(&output(tool, &["debug", "models"])).unwrap_or_default();
            let all = all["models"].as_array().cloned().unwrap_or_default();
            named(tool, all.iter().filter(|m| m["visibility"] == "list"), "slug", "display_name")
        }
        Tool::Gemini => {
            let all: Value = serde_json::from_str(&output(tool, &["models", "--output-format", "json"])).unwrap_or_default();
            named(tool, all.as_array().into_iter().flatten(), "id", "displayName")
        }
        Tool::Copilot => {
            let all = crate::rpc::copilot(&["models.list"]).pop().unwrap_or_default();
            let mut all = named(tool, all["models"].as_array().into_iter().flatten(), "id", "name");
            if !all.iter().any(|a| a["id"] == "copilot:auto") {
                all.insert(0, entry(tool, "auto", "Auto"));
            }
            all
        }
        Tool::Ollama => output(tool, &["list"])
            .lines()
            .skip(1)
            .filter_map(|l| l.split_whitespace().next())
            .map(|m| entry(tool, m, &name(tool, m)))
            .collect(),
        Tool::Own => own::offered()
            .into_iter()
            .flat_map(|one| one.unwrap_or_else(|id| known(&read()).into_iter().filter(|a| of(a, &format!("own:{id}/"))).collect()))
            .collect(),
    }
}

fn read() -> Value {
    let saved = std::fs::read_to_string(chats::state().join("ais.json")).unwrap_or_default();
    serde_json::from_str(&saved).unwrap_or(Value::Null)
}

fn known(saved: &Value) -> Vec<Value> {
    saved["ais"].as_array().cloned().unwrap_or_default()
}

fn of(ai: &Value, start: &str) -> bool {
    ai["id"].as_str().is_some_and(|id| id.starts_with(start))
}

/// Puts these models in the place of what the connection had.
pub fn replace(id: &str, new: &[Value]) {
    let mut saved = read();
    let mut all = known(&saved);
    all.retain(|a| !of(a, &format!("own:{id}/")));
    all.extend_from_slice(new);
    if !saved.is_object() {
        // the other tools were never asked: that is still to do
        saved = json!({"time": 0});
    }
    saved["ais"] = json!(all);
    keep("ais.json", &saved);
}

fn named<'a>(tool: Tool, all: impl Iterator<Item = &'a Value>, id: &str, label: &str) -> Vec<Value> {
    all.filter_map(|m| {
        let id = m[id].as_str()?;
        // a name that is only the id again reads better taken apart
        let label = m[label].as_str().filter(|l| *l != id).map_or_else(|| name(tool, id), Into::into);
        Some(entry(tool, id, &label))
    })
    .collect()
}

/// Saves it whole or not at all.
pub fn keep(name: &str, what: &Value) {
    if let Ok(dir) = chats::private_dir(chats::state()) {
        let part = dir.join(format!("{name}.{}.part", std::process::id()));
        if std::fs::write(&part, what.to_string()).is_ok() {
            let _ = std::fs::rename(part, dir.join(name));
        }
    }
}

/// What was offered last time, without the tools that are gone by now.
pub fn saved() -> Value {
    let mut saved = read();
    let old = saved["time"].as_u64().is_none_or(|t| now().saturating_sub(t) > DAY);
    let mut all = Vec::new();
    let mut unknown = false;
    for tool in TOOLS.into_iter().filter(|t| t.here()) {
        let known = saved["ais"].as_array_mut().into_iter().flatten().filter(|a| of(a, &format!("{}:", tool.id())));
        let before = all.len();
        all.extend(known.map(Value::take));
        if all.len() == before {
            unknown = true;
            if tool == Tool::Claude {
                all.extend(offered(tool));
            }
        }
    }
    json!({"ais": all, "old": old || unknown})
}

pub fn ask_all() -> Value {
    let asked: Vec<_> = TOOLS
        .into_iter()
        .filter(|t| t.here())
        .map(|tool| (tool, std::thread::spawn(move || offered(tool))))
        .collect();
    let mut before = saved();
    let mut all = Vec::new();
    for (tool, answer) in asked {
        let mut answer = answer.join().unwrap_or_default();
        if answer.is_empty() {
            // no internet, say: what it had is still the best guess
            let known = before["ais"].as_array_mut().into_iter().flatten().filter(|a| of(a, &format!("{}:", tool.id())));
            answer = known.map(Value::take).collect();
        }
        all.extend(answer);
    }
    let all = json!({"time": now(), "ais": all});
    keep("ais.json", &all);
    json!({"ais": all["ais"], "old": false})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_like_names() {
        for (model, wanted) in [
            ("opencode/deepseek-v4.1-flash-free", "Deepseek V4.1 Flash"),
            ("openrouter/~anthropic/claude-opus-latest", "Claude Opus Latest"),
            ("openrouter/openai/gpt-oss-120b:free", "GPT OSS 120b"),
            ("claude-opus-5-6", "Claude Opus 5.6"),
            ("claude-sonnet-5", "Claude Sonnet 5"),
        ] {
            assert_eq!(name(Tool::OpenCode, model), wanted);
        }
    }

    #[test]
    fn what_can_cost_money_is_never_called_free() {
        assert!(!free("openrouter/a/freedom") && !free("openrouter/x/y-free") && free("openrouter/x/y:free"));
        assert_eq!(note(Tool::OpenCode, "opencode/big-pickle"), "Only in OpenCode itself");
    }
}
