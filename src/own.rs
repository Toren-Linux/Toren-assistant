//! AIs the person connects: a company's API with a key of their own, or a
//! model that a program on this computer serves. All speak the same language,
//! the chat completions of OpenAI.
//!
//! A key is a file of its own that only this person can read, already in the
//! form of the header curl sends: as an argument, every user could read it.

use crate::{chats, models};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const BEARER: &str = "Authorization: Bearer ";

#[derive(Clone, PartialEq, Debug)]
pub struct Own {
    pub id: String,
    pub name: String,
    pub address: String,
}

fn dir() -> PathBuf {
    chats::state().join("own")
}

fn keep(name: &str, text: &str) -> Result<(), String> {
    let dir = chats::private_dir(dir())?;
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&part).map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes()).and_then(|()| fs::rename(&part, dir.join(name))).map_err(|e| format!("It could not be saved: {e}"))
}

pub fn all() -> Vec<Own> {
    let text = fs::read_to_string(dir().join("list.json")).unwrap_or_default();
    let all: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    let read = |v: &Value| {
        let of = |k: &str| v[k].as_str().map(String::from);
        Some(Own { id: of("id")?, name: of("name")?, address: of("address")? })
    };
    // the id becomes a file name, the address an argument
    all.iter().filter_map(read).filter(|o| o.id == slug(&o.id) && address(&o.address).as_ref() == Ok(&o.address)).collect()
}

fn save(all: &[Own]) -> Result<(), String> {
    keep("list.json", &json!(all.iter().map(|o| json!({"id": o.id, "name": o.name, "address": o.address})).collect::<Vec<_>>()).to_string())
}

/// `groq/llama-4` is the model llama-4 of the connection groq.
pub fn split(model: &str) -> Option<(Own, &str)> {
    let (id, model) = model.split_once('/')?;
    all().into_iter().find(|o| o.id == id).filter(|_| !model.is_empty()).map(|o| (o, model))
}

fn slug(name: &str) -> String {
    let all: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    all.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect()
}

fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, r)| r);
    let rest = rest.split('/').next().unwrap_or("");
    match rest.strip_prefix('[') {
        Some(six) => six.split(']').next().unwrap_or(""),
        None => rest.split(':').next().unwrap_or(""),
    }
}

/// On this computer.
pub fn here(address: &str) -> bool {
    let host = host(address);
    host == "localhost" || host == "::1" || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

/// On this computer or in the home network.
fn near(address: &str) -> bool {
    let host = host(address);
    here(address)
        || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_private())
        || [".local", ".lan", ".home.arpa"].iter().any(|end| host.ends_with(end))
}

/// The address as it is used, or what is wrong with it.
fn address(said: &str) -> Result<String, String> {
    let mut a = said.trim().trim_end_matches('/').to_string();
    if !a.contains("://") {
        a = format!("{}://{a}", if near(&a) { "http" } else { "https" });
    }
    // what people copy out of a manual
    for end in ["/chat/completions", "/models"] {
        a = a.strip_suffix(end).unwrap_or(&a).to_string();
    }
    let fine = |b: u8| b.is_ascii_alphanumeric() || b"-._~:/%[]".contains(&b);
    if !a.bytes().all(fine) || a.ends_with(':') || host(&a).is_empty() || !(a.starts_with("http://") || a.starts_with("https://")) {
        return Err("That is not an address. It looks like https://api.example.com/v1".into());
    }
    if a.starts_with("http://") && !near(&a) {
        return Err("That address is not protected: others could read your key and your chats on the way. Use one with https.".into());
    }
    // a bare address gets the usual path
    let rest = a.split_once("://").map_or("", |(_, r)| r);
    Ok(if rest.contains('/') { a } else { format!("{a}/v1") })
}

fn curl(address: &str) -> Command {
    let mut c = Command::new("curl");
    // -q: no settings of the person. It follows no redirect, so the key goes nowhere else
    c.args(["-q", "--silent", "--show-error", "--no-buffer", "--proto", "=http,https"]);
    if here(address) {
        c.args(["--noproxy", "*"]);
    }
    c
}

/// Asks for an answer; the question comes on stdin.
pub fn asking(own: &Own) -> Command {
    let mut c = curl(&own.address);
    c.args(["--header", "Content-Type: application/json", "--data-binary", "@-", "--write-out", "\nhttp:%{http_code}\n"]);
    let key = dir().join(format!("{}.key", own.id));
    if key.exists() {
        let mut from = std::ffi::OsString::from("@");
        from.push(key);
        c.arg("--header").arg(from);
    }
    c.arg(format!("{}/chat/completions", own.address));
    c
}

/// The status and the text of a page, or why there is none.
fn get(url: &str, key: &str) -> Result<(u16, String), String> {
    let mut c = curl(url);
    c.args(["--max-time", "15", "--write-out", "\n%{http_code}", "--header", "@-", url]);
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("curl did not start: {e}"))?;
    let head = if key.is_empty() {
        String::new()
    } else if host(url) == "api.anthropic.com" {
        format!("x-api-key: {key}\nanthropic-version: 2023-06-01\n")
    } else {
        format!("{BEARER}{key}\n")
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(head.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (page, code) = text.rsplit_once('\n').unwrap_or(("", ""));
    match code.trim().parse().unwrap_or(0) {
        0 => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
        code => Ok((code, page.into())),
    }
}

fn key_of(own: &Own) -> String {
    let text = fs::read_to_string(dir().join(format!("{}.key", own.id))).unwrap_or_default();
    text.trim().strip_prefix(BEARER).unwrap_or("").into()
}

/// The models it offers, or what is wrong in plain words.
fn ask_models(own: &Own, key: &str) -> Result<Vec<Value>, String> {
    let name = &own.name;
    let ask = |url: String| {
        let (code, page) = get(&url, key).map_err(|_| {
            if here(&own.address) {
                format!("Nothing answers at {}. Start {name} and its server first.", own.address)
            } else {
                format!("{name} cannot be reached. Is the internet on, and the address right?")
            }
        })?;
        match code {
            200..=299 => Ok(page),
            401 | 403 if key.is_empty() => Err(format!("{name} wants a key.")),
            400 | 401 | 403 => Err(format!("{name} did not accept the key.")),
            404 => Err(format!("There is no AI at {}. Check the address.", own.address)),
            429 => Err(format!("The limit of {name} is used up for now.")),
            _ => Err(format!("{name} has a problem right now ({code}). Try again later.")),
        }
    };
    if host(&own.address) == "openrouter.ai" {
        // it shows its models to everybody, so they say nothing about the key
        ask(format!("{}/key", own.address))?;
    }
    let page: Value = serde_json::from_str(&ask(format!("{}/models", own.address))?).unwrap_or_default();
    let list = page["data"].as_array().or(page.as_array()).ok_or(format!("There is no AI at {}. Check the address.", own.address))?;
    Ok(list.iter().filter(|m| m["id"].as_str().is_some_and(talks)).cloned().collect())
}

/// Not the ones for pictures, sound and searching.
fn talks(model: &str) -> bool {
    let low = model.to_lowercase();
    !["embed", "whisper", "tts", "dall-e", "moderation", "image", "transcribe", "realtime", "rerank", "imagen", "veo-", "sora"].iter().any(|w| low.contains(w))
}

fn note(own: &Own, model: &str) -> &'static str {
    if here(&own.address) {
        "On this laptop"
    } else if near(&own.address) {
        "In your network"
    } else if host(&own.address) == "openrouter.ai" && model.ends_with(":free") {
        "Free"
    } else {
        "Uses your key"
    }
}

fn entries(own: &Own, list: &[Value]) -> Vec<Value> {
    let mut all: Vec<Value> = list
        .iter()
        .filter_map(|m| {
            // Google writes models/ before each of them
            let id = m["id"].as_str()?;
            let id = id.strip_prefix("models/").unwrap_or(id);
            let name = m["display_name"].as_str().map_or_else(|| models::name(crate::ai::Tool::Own, id), Into::into);
            Some(json!({"id": format!("own:{}/{id}", own.id), "tool": own.name, "name": name, "note": note(own, id)}))
        })
        .collect();
    all.sort_by_key(|m| m["note"] != "Free");
    all
}

/// The models of every connection. `Err` holds the name of one that did not answer.
pub fn offered() -> Vec<Result<Vec<Value>, String>> {
    let asked: Vec<_> = all()
        .into_iter()
        .map(|own| (own.id.clone(), std::thread::spawn(move || ask_models(&own, &key_of(&own)).map(|list| entries(&own, &list)))))
        .collect();
    asked.into_iter().map(|(id, a)| a.join().ok().and_then(Result::ok).ok_or(id)).collect()
}

/// `{"name", "address", "key"}` on stdin. It is tried before it is saved.
pub fn connect() -> Result<Value, String> {
    let mut said = String::new();
    std::io::stdin().take(20_000).read_to_string(&mut said).map_err(|e| e.to_string())?;
    let said: Value = serde_json::from_str(&said).map_err(|_| "That could not be read.")?;
    let of = |k: &str| said[k].as_str().unwrap_or("").trim().to_string();
    let key = of("key");
    if !key.bytes().all(|b| b.is_ascii_graphic()) || key.len() > 4000 {
        return Err("That is not a key: it has spaces or odd letters in it.".into());
    }
    let own = Own { id: slug(&of("name")), name: of("name").chars().filter(|c| !c.is_control()).take(40).collect(), address: address(&of("address"))? };
    if own.id.is_empty() {
        return Err("Give it a name first.".into());
    }
    let list = entries(&own, &ask_models(&own, &key)?);
    if list.is_empty() {
        return Err(if here(&own.address) {
            format!("{} has no model yet. Load one there first.", own.name)
        } else {
            format!("{} offers no model to chat with.", own.name)
        });
    }
    if key.is_empty() {
        let _ = fs::remove_file(dir().join(format!("{}.key", own.id)));
    } else {
        keep(&format!("{}.key", own.id), &format!("{BEARER}{key}\n"))?;
    }
    let mut all = all();
    match all.iter_mut().find(|o| o.id == own.id) {
        Some(old) => *old = own.clone(),
        None => all.push(own.clone()),
    }
    save(&all)?;
    models::replace(&own.id, &list);
    Ok(json!({"type": "connected", "tool": own.name, "ai": list[0]["id"], "models": list.len()}))
}

/// What the panel shows. The key is not part of it.
pub fn list() -> Value {
    json!(all().iter().map(|o| json!({"id": o.id, "name": o.name, "address": o.address, "key": !key_of(o).is_empty()})).collect::<Vec<_>>())
}

pub fn disconnect(id: &str) -> Result<(), String> {
    let mut all = all();
    let before = all.len();
    all.retain(|o| o.id != id);
    if all.len() == before {
        return Err("There is no such connection.".into());
    }
    let key = dir().join(format!("{id}.key"));
    if key.exists() {
        fs::remove_file(key).map_err(|e| format!("The key could not be removed: {e}"))?;
    }
    save(&all)?;
    models::replace(id, &[]);
    Ok(())
}

/// What is left of each, from the two companies that tell it to a key.
pub fn usage() -> Vec<Value> {
    let asked: Vec<_> = all().into_iter().map(|own| std::thread::spawn(move || left(&own))).collect();
    asked.into_iter().filter_map(|a| a.join().ok()).collect()
}

fn left(own: &Own) -> Value {
    let page = |url: &str| -> Value {
        let page = get(url, &key_of(own)).ok().filter(|(code, _)| *code == 200);
        page.and_then(|(_, text)| serde_json::from_str(&text).ok()).unwrap_or_default()
    };
    let mut out = if near(&own.address) {
        json!({"note": if here(&own.address) { "No limit: it runs on this laptop." } else { "No limit: it runs in your network." }})
    } else {
        match host(&own.address) {
            "openrouter.ai" => openrouter(&page("https://openrouter.ai/api/v1/key"), &page("https://openrouter.ai/api/v1/credits")),
            "api.deepseek.com" => deepseek(&page("https://api.deepseek.com/user/balance")),
            _ => json!({"note": "It does not say. Look on its website, where you got the key."}),
        }
    };
    out["tool"] = json!(own.name);
    out["program"] = json!("");
    out
}

fn openrouter(key: &Value, credits: &Value) -> Value {
    let (key, credits) = (&key["data"], &credits["data"]);
    let mut out = json!({"limits": [], "link": "https://openrouter.ai/settings/credits"});
    if let (Some(total), Some(used)) = (credits["total_credits"].as_f64(), credits["total_usage"].as_f64()) {
        out["note"] = json!(format!("Credit left: ${:.2}", (total - used).max(0.0)));
    } else if let Some(used) = key["usage"].as_f64() {
        out["note"] = json!(format!("This key has used ${used:.2} so far."));
    } else {
        out["note"] = json!("No answer. Is the internet on?");
    }
    if let (Some(limit), Some(left)) = (key["limit"].as_f64().filter(|l| *l > 0.0), key["limit_remaining"].as_f64()) {
        out["limits"] = json!([{"name": "Limit of this key", "used": (100.0 - left / limit * 100.0).clamp(0.0, 100.0), "count": format!("${:.2} of ${limit:.2}", limit - left)}]);
    }
    out
}

fn deepseek(v: &Value) -> Value {
    let all: Vec<String> = v["balance_infos"].as_array().into_iter().flatten()
        .filter_map(|b| Some(format!("{} {}", b["total_balance"].as_str()?, b["currency"].as_str()?))).collect();
    json!({"note": if all.is_empty() { "No answer. Is the internet on?".into() } else { format!("Credit left: {}", all.join(", ")) }})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_never_goes_out_unprotected() {
        for bad in ["http://api.example.com/v1", "http://8.8.8.8/v1", "http://localhost.evil.com/v1", "http://127.0.0.1.evil.com", "http://a.com?x=127.0.0.1",
            "ftp://127.0.0.1", "file:///etc/passwd", "https://", "https://a b", "http://localhost@evil.com/v1", "-K/etc/x y"] {
            assert!(address(bad).is_err(), "{bad} became {:?}", address(bad));
        }
    }

    #[test]
    fn an_address_is_made_whole() {
        for (said, wanted) in [("127.0.0.1:1234", "http://127.0.0.1:1234/v1"), ("localhost:8080/v1/", "http://localhost:8080/v1"),
            ("https://api.groq.com/openai/v1/chat/completions", "https://api.groq.com/openai/v1"), ("192.168.1.5:99", "http://192.168.1.5:99/v1"),
            ("api.example.com", "https://api.example.com/v1"), ("http://[::1]:80", "http://[::1]:80/v1")] {
            assert_eq!(address(said).as_deref(), Ok(wanted), "{said}");
            assert_eq!(address(wanted).as_deref(), Ok(wanted), "it stays the same");
        }
    }

    #[test]
    fn a_name_cannot_leave_the_folder() {
        assert_eq!(slug("../../My  AI!"), "my-ai");
        assert_eq!(slug("ज"), "");
    }

    #[test]
    fn credit_is_read() {
        let v = openrouter(&json!({"data": {"usage": 1.5, "limit": 10, "limit_remaining": 7.5}}), &json!({"data": {"total_credits": 5, "total_usage": 1.25}}));
        assert_eq!((&v["note"], &v["limits"][0]["used"]), (&json!("Credit left: $3.75"), &json!(25.0)));
        assert_eq!(openrouter(&json!({"data": {"usage": 0, "limit": null}}), &Value::Null)["note"], "This key has used $0.00 so far.");
        assert_eq!(deepseek(&json!({"balance_infos": [{"currency": "USD", "total_balance": "1.10"}]}))["note"], "Credit left: 1.10 USD");
    }
}
