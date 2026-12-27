//! Questions to the two tools that answer them only as a running program:
//! Codex, one JSON object per line, and Copilot, each with its length before it.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

/// The program ends by itself after this many seconds, answer or not.
const PATIENCE: &str = "20";

fn talk<T>(args: &[&str], with: impl FnOnce(ChildStdin, BufReader<ChildStdout>) -> T) -> Option<T> {
    let mut child = Command::new("timeout")
        .arg(PATIENCE)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let out = with(child.stdin.take()?, BufReader::new(child.stdout.take()?));
    unsafe { libc::kill(-(child.id() as i32), libc::SIGTERM) };
    let _ = child.wait();
    Some(out)
}

/// The answers in the order of the questions; `{"error": ...}` where there is none.
fn collect(count: usize, mut next: impl FnMut() -> Option<Value>) -> Vec<Value> {
    let mut answers = vec![json!({"error": ""}); count];
    let mut missing = count;
    while missing > 0 {
        let Some(v) = next() else { break };
        // 0 is the greeting
        let Some(n) = v["id"].as_u64().filter(|n| (1..=count as u64).contains(n)) else { continue };
        let error = v["error"]["message"].as_str();
        answers[n as usize - 1] = error.map_or_else(|| v["result"].clone(), |e| json!({"error": e}));
        missing -= 1;
    }
    answers
}

pub fn codex(methods: &[&str]) -> Vec<Value> {
    talk(&["codex", "app-server"], |mut to, mut from| {
        let me = json!({"clientInfo": {"name": "toren-assistant", "version": env!("CARGO_PKG_VERSION")}});
        let _ = writeln!(to, "{}", json!({"id": 0, "method": "initialize", "params": me}));
        let _ = writeln!(to, "{}", json!({"method": "initialized"}));
        for (n, method) in methods.iter().enumerate() {
            let _ = writeln!(to, "{}", json!({"id": n + 1, "method": method}));
        }
        collect(methods.len(), || {
            let mut line = String::new();
            (from.read_line(&mut line).ok()? > 0).then(|| serde_json::from_str(&line).unwrap_or_default())
        })
    })
    .unwrap_or_default()
}

pub fn copilot(methods: &[&str]) -> Vec<Value> {
    talk(&["copilot", "--headless", "--stdio", "--no-auto-update"], |mut to, mut from| {
        for (n, method) in methods.iter().enumerate() {
            let text = json!({"jsonrpc": "2.0", "id": n + 1, "method": method, "params": {}}).to_string();
            let _ = write!(to, "Content-Length: {}\r\n\r\n{text}", text.len());
        }
        let _ = to.flush();
        collect(methods.len(), || {
            let mut length = 0;
            loop {
                let mut line = String::new();
                if from.read_line(&mut line).ok()? == 0 {
                    return None;
                }
                match line.trim().split_once(':') {
                    Some((name, value)) if name.eq_ignore_ascii_case("content-length") => length = value.trim().parse().ok()?,
                    None if line.trim().is_empty() && length > 0 => break,
                    _ => {}
                }
            }
            let mut text = vec![0; std::cmp::min(length, 8 << 20)];
            from.read_exact(&mut text).ok()?;
            Some(serde_json::from_slice(&text).unwrap_or_default())
        })
    })
    .unwrap_or_default()
}
