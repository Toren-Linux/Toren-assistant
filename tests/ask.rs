//! The whole program against pretend AI tools: nothing goes online.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct Box_(PathBuf);
impl Drop for Box_ {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn boxed(name: &str, claude: &str, opencode: &str) -> Box_ {
    let dir = std::env::temp_dir().join(format!("toren-assistant-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    for (tool, script) in [("claude", claude), ("opencode", opencode)] {
        self::tool(&dir, tool, script);
    }
    Box_(dir)
}

fn tool(dir: &Path, name: &str, script: &str) {
    let file = dir.join("bin").join(name);
    std::fs::write(&file, format!("#!/bin/sh\nT='{}'\n{script}", dir.display())).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn run(dir: &Path, args: &[&str], question: &str) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_toren-assistant"))
        .args(args)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.join("bin").display()))
        .env("HOME", dir)
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TOREN_ASSISTANT_SKILLS", dir.join("skills"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(question.as_bytes()).unwrap();
    child
}

fn lines(child: Child) -> Vec<Value> {
    let out = child.wait_with_output().unwrap().stdout;
    String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

const DELTA: &str = r#"say() { printf '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"%s"}}}\n' "$1"; }"#;

#[test]
fn a_chat_goes_on_with_another_ai() {
    let claude = format!("cat >$T/asked; {DELTA}\nsay 'Hel'; say 'lo'; echo '{{\"type\":\"result\",\"is_error\":false}}'");
    let b = boxed("goes-on", &claude, "cat >$T/asked; echo '{\"type\":\"text\",\"part\":{\"text\":\"Bye\"}}'");
    let first = lines(run(&b.0, &["ask", "claude:haiku"], "Who are you?"));
    let kinds: Vec<_> = first.iter().map(|l| l["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["start", "delta", "delta", "done"]);
    let id = first[0]["chat"].as_str().unwrap();
    lines(run(&b.0, &["ask", "opencode:opencode/big-pickle", id], "And now?"));
    let asked = std::fs::read_to_string(b.0.join("asked")).unwrap();
    assert!(asked.contains("Me: Who are you?") && asked.contains("You: Hello") && asked.ends_with("And now?"), "{asked}");
    let chat = &lines(run(&b.0, &["chat", id], ""))[0];
    assert_eq!(chat["messages"].as_array().unwrap().len(), 4);
    assert_eq!(chat["messages"][3]["ai"], "OpenCode · Big Pickle");
    let file = b.0.join(format!("state/toren-assistant/chats/{id}.json"));
    assert_eq!(std::fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(lines(run(&b.0, &["chats"], ""))[0][0]["title"], "Who are you?");
    lines(run(&b.0, &["delete", id], ""));
    assert_eq!(lines(run(&b.0, &["chats"], ""))[0].as_array().unwrap().len(), 0);
}

#[test]
fn stop_ends_the_tool_and_keeps_what_it_said() {
    let claude = format!("{DELTA}\nsay 'Half an'\nsleep 60 & echo $! >$T/pid\nwait");
    let b = boxed("stop", &claude, "");
    let mut child = run(&b.0, &["ask", "claude:haiku"], "Long story");
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    let start: Value = serde_json::from_str(&line).unwrap();
    out.read_line(&mut line).unwrap();
    while !b.0.join("pid").exists() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Command::new("kill").arg(child.id().to_string()).status().unwrap();
    let asked = std::time::Instant::now();
    child.wait().unwrap();
    assert!(asked.elapsed().as_millis() < 1000, "the tool did not end when it was told to");
    let chat = &lines(run(&b.0, &["chat", start["chat"].as_str().unwrap()], ""))[0];
    assert_eq!(chat["messages"][1]["text"], "Half an");
    assert_eq!(chat["messages"][1]["stopped"], true);
    let pid = std::fs::read_to_string(b.0.join("pid")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let state = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim())).unwrap_or_default();
    assert!(state.is_empty() || state.contains(") Z "), "the tool still runs");
}

#[test]
fn an_ai_can_ask_for_the_hardware() {
    let claude = format!("cat >$T/asked; {DELTA}\nif grep -q '^Processor: ' $T/asked; then say 'All cool'; else say 'One moment. '; say '[[hard'; say 'ware]]'; fi; echo '{{\"type\":\"result\",\"is_error\":false}}'");
    let b = boxed("hardware", &claude, "");
    let out = lines(run(&b.0, &["ask", "claude:haiku"], "How hot is it?"));
    let kinds: Vec<_> = out.iter().map(|l| l["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["start", "delta", "hardware", "delta", "done"]);
    assert!(!out.iter().any(|l| l.to_string().contains("[[")));
    let asked = std::fs::read_to_string(b.0.join("asked")).unwrap();
    assert!(asked.contains("How hot is it?") && asked.contains("\nMemory: "), "{asked}");
    let chat = lines(run(&b.0, &["chat", out[0]["chat"].as_str().unwrap()], "")).remove(0);
    assert_eq!((&chat["messages"][1]["text"], &chat["messages"][1]["looked"]), (&"All cool".into(), &true.into()));
    assert_eq!(chat["messages"].as_array().unwrap().len(), 2);
}

#[test]
fn every_tool_is_shown_also_when_it_is_missing() {
    let b = boxed("tools", "", "");
    let all = lines(run(&b.0, &["tools"], "")).remove(0);
    let here = |name| all.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["here"].as_bool().unwrap();
    assert!(here("Claude Code") && here("OpenCode") && !here("Antigravity"));
    assert_eq!(all.as_array().unwrap().len(), 8);
}

#[test]
fn tools_in_the_home_folder_are_found_from_the_launcher() {
    let b = boxed("home", "", "");
    for (dir, name, says) in [(".local/bin", "agy", "home"), (".nvm/versions/node/v9.1.0/bin", "codex", "old"), (".nvm/versions/node/v22.3.0/bin", "codex", "new")] {
        std::fs::create_dir_all(b.0.join(dir)).unwrap();
        std::fs::create_dir_all(b.0.join("x")).unwrap();
        tool(&b.0, "moving", &format!("[ \"$1\" = debug ] && echo '{{\"models\":[{{\"slug\":\"{says}\",\"visibility\":\"list\"}}]}}' || printf '{says}\\tHome\\n'"));
        std::fs::rename(b.0.join("bin/moving"), b.0.join(dir).join(name)).unwrap();
    }
    // what the desktop gives to the programs it opens
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_toren-assistant")).args(args).env("PATH", "/usr/bin:/bin").env("HOME", &b.0)
            .env("XDG_STATE_HOME", b.0.join("state")).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(&["tools"]).contains(r#""name":"Antigravity","here":true"#));
    let ais = run(&["ais", "new"]);
    assert!(ais.contains("agy:home") && ais.contains("codex:new"), "{ais}");
}

#[test]
fn a_used_up_limit_is_said_plainly() {
    let b = boxed("limit", "echo 'Not logged in' >&2; exit 1",
        "echo '{\"type\":\"error\",\"error\":{\"message\":\"Free usage limit reached.\",\"status\":429}}'; exit 1");
    let out = lines(run(&b.0, &["ask", "opencode:opencode/x-free"], "Hi"));
    assert_eq!(out[1]["type"], "error");
    assert!(out[1]["text"].as_str().unwrap().starts_with("OpenCode gives X only to its own app"));
    // and it still says so when the chat is opened again
    let saved = lines(run(&b.0, &["chat", out[0]["chat"].as_str().unwrap()], "")).remove(0);
    assert_eq!(saved["messages"][1]["role"], "error");
    let out = lines(run(&b.0, &["ask", "claude:haiku"], "Hi"));
    assert!(out[1]["text"].as_str().unwrap().contains("not signed in"));
}

#[test]
fn antigravity_gets_its_own_kind_of_question() {
    let b = boxed("agy", "", "");
    tool(&b.0, "agy", "cat >$T/asked\necho '{\"event\":\"step_update\",\"step_update\":{\"step_type\":\"agent_response\",\"text_delta\":\"Hi\"}}'\necho '{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"response\":\"Hi\"}}'");
    let out = lines(run(&b.0, &["ask", "agy:gemini-x-low"], "Hello \"you\""));
    assert_eq!(out[1]["text"], "Hi");
    assert_eq!(out[2]["type"], "done");
    let asked: Value = serde_json::from_str(&std::fs::read_to_string(b.0.join("asked")).unwrap()).unwrap();
    assert!(asked["message"]["content"].as_str().unwrap().ends_with("Hello \"you\""));
}

#[test]
fn codex_answers_with_its_commands_off() {
    let b = boxed("codex", "", "");
    tool(&b.0, "codex", "[ \"$1\" = features ] && { echo 'shell_tool stable true'; echo 'apps stable true'; exit; }\n\
        echo \"$@\" >$T/args; cat >$T/asked\n\
        echo '{\"type\":\"error\",\"message\":\"Reconnecting 1/5\"}'\n\
        echo '{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"Hi\"}}'");
    let out = lines(run(&b.0, &["ask", "codex:gpt-9"], "Hello"));
    assert_eq!((&out[1]["text"], &out[2]["type"]), (&"Hi".into(), &"done".into()));
    let args = std::fs::read_to_string(b.0.join("args")).unwrap();
    for wanted in ["--disable shell_tool", "--disable apps", "--sandbox read-only", "--ignore-user-config"] {
        assert!(args.contains(wanted), "{wanted}: {args}");
    }
    // one that cannot turn its commands off is not asked at all
    std::fs::remove_file(b.0.join("asked")).unwrap();
    tool(&b.0, "codex", "[ \"$1\" = features ] && exit; cat >$T/asked");
    let out = lines(run(&b.0, &["ask", "codex:gpt-9"], "Hello"));
    assert!(out[1]["text"].as_str().unwrap().contains("Update Codex") && !b.0.join("asked").exists());
}

#[test]
fn ollama_says_when_it_is_not_running() {
    let b = boxed("ollama", "", "");
    tool(&b.0, "ollama", "printf 'NAME  ID  SIZE\\nqwen3:4b  a1  2 GB\\ngpt-oss:120b-cloud  b2  -\\n'");
    let ais = lines(run(&b.0, &["ais", "new"], "")).remove(0)["ais"].to_string();
    assert!(ais.contains("ollama:qwen3:4b") && ais.contains("On this laptop") && ais.contains("needs an Ollama account"), "{ais}");
    tool(&b.0, "curl", "cat >$T/asked; echo '{\"message\":{\"content\":\"Hi\"}}'");
    assert_eq!(lines(run(&b.0, &["ask", "ollama:qwen3:4b"], "Hello"))[1]["text"], "Hi");
    let asked: Value = serde_json::from_str(&std::fs::read_to_string(b.0.join("asked")).unwrap()).unwrap();
    assert_eq!(asked["model"], "qwen3:4b");
    assert!(asked["messages"][1]["content"].as_str().unwrap().ends_with("Hello"));
    tool(&b.0, "curl", "echo 'curl: (7) Failed to connect to 127.0.0.1 port 11434' >&2; exit 7");
    assert!(lines(run(&b.0, &["ask", "ollama:qwen3:4b"], "Hello"))[1]["text"].as_str().unwrap().contains("ollama serve"));
}

/// A pretend API on this computer: gives `pages` out by path, and tells what came in.
fn api(pages: &'static [(&'static str, &'static str, &'static str)]) -> (u16, std::sync::mpsc::Receiver<String>) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0);
            while !head.ends_with("\r\n\r\n") && from.read_line(&mut head).unwrap_or(0) > 0 {}
            for line in head.lines() {
                if let Some(n) = line.to_lowercase().strip_prefix("content-length: ") {
                    length = n.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            std::io::Read::read_exact(&mut from, &mut body).unwrap();
            let page = pages.iter().find(|(path, ..)| head.split(' ').nth(1) == Some(path));
            let (status, text) = page.map_or(("404 No", ""), |(_, status, text)| (status, text));
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).unwrap();
            let _ = tx.send(head + &String::from_utf8(body).unwrap());
        }
    });
    (port, rx)
}

const MODELS: &str = r#"{"object":"list","data":[{"id":"models/tiny-1"},{"id":"text-embed-1"}]}"#;

#[test]
fn an_api_is_connected_asked_and_forgotten() {
    let (port, came) = api(&[("/v1/models", "200 OK", MODELS), ("/v1/chat/completions", "200 OK",
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\ndata: [DONE]\n\n")]);
    let b = boxed("own", "", "");
    let said = lines(run(&b.0, &["connect"], &format!("{{\"name\":\"My AI\",\"address\":\"127.0.0.1:{port}\",\"key\":\"sk-hidden\"}}")));
    assert_eq!((&said[0]["type"], &said[0]["ai"], &said[0]["models"]), (&"connected".into(), &"own:my-ai/tiny-1".into(), &1.into()));
    assert!(came.recv().unwrap().contains("Authorization: Bearer sk-hidden"));

    let ais = &lines(run(&b.0, &["ais"], ""))[0];
    let mine = ais["ais"].as_array().unwrap().iter().find(|a| a["tool"] == "My AI").unwrap();
    assert_eq!((&mine["name"], &mine["note"]), (&"Tiny 1".into(), &"On this laptop".into()));

    let out = lines(run(&b.0, &["ask", "own:my-ai/tiny-1"], "Who are you?"));
    assert_eq!((&out[2]["text"], &out[3]["type"]), (&"lo".into(), &"done".into()));
    let asked = came.recv().unwrap();
    assert!(asked.contains("Authorization: Bearer sk-hidden") && asked.contains(r#""model":"tiny-1""#) && asked.contains("Who are you?"), "{asked}");
    let chat = lines(run(&b.0, &["chat", out[0]["chat"].as_str().unwrap()], "")).remove(0);
    assert_eq!(chat["messages"][1]["ai"], "My AI · Tiny 1");

    let key = b.0.join("state/toren-assistant/own/my-ai.key");
    assert_eq!(std::fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!lines(run(&b.0, &["connections"], ""))[0].to_string().contains("hidden"));
    lines(run(&b.0, &["disconnect", "my-ai"], ""));
    assert!(!key.exists() && !lines(run(&b.0, &["ais"], ""))[0].to_string().contains("tiny"));
    assert!(lines(run(&b.0, &["ask", "own:my-ai/tiny-1"], "Hi"))[0]["type"] == "error");
}

#[test]
fn a_wrong_key_is_not_saved() {
    let (port, _came) = api(&[("/v1/models", "401 No", r#"{"error":{"message":"bad"}}"#)]);
    let b = boxed("wrong-key", "", "");
    let connect = |address: String| {
        let said = lines(run(&b.0, &["connect"], &format!("{{\"name\":\"X\",\"address\":\"{address}\",\"key\":\"k\"}}")));
        said[0]["text"].as_str().unwrap().to_string()
    };
    assert_eq!(connect(format!("127.0.0.1:{port}")), "X did not accept the key.");
    assert!(connect("127.0.0.1:9".into()).contains("Start X"));
    assert!(connect("http://example.com/v1".into()).contains("not protected"));
    assert!(!b.0.join("state/toren-assistant/own").exists());
}

#[test]
fn what_is_left_is_kept_for_the_next_time() {
    let b = boxed("usage", "echo '{\"result\":\"Current session: 6% used · resets Dec 27, 5:40pm (Asia/Kolkata)\"}'", "");
    assert_eq!(lines(run(&b.0, &["usage"], ""))[0]["time"], 0);
    let new = lines(run(&b.0, &["usage", "new"], "")).remove(0);
    let claude = new["usage"].as_array().unwrap().iter().find(|u| u["program"] == "claude").unwrap();
    assert_eq!(claude["limits"][0]["used"], 6.0);
    assert_eq!(lines(run(&b.0, &["usage"], ""))[0], new);
}

#[test]
fn grok_sees_none_of_the_files() {
    let works = Command::new("bwrap").args(["--ro-bind", "/", "/", "--unshare-all", "true"]).status();
    if !works.is_ok_and(|s| s.success()) {
        return eprintln!("no bwrap here");
    }
    let b = boxed("grok", "", "");
    std::fs::create_dir_all(b.0.join(".grok/hooks")).unwrap();
    std::fs::write(b.0.join("secret"), "x").unwrap();
    std::fs::write(b.0.join(".grok/hooks/h"), "x").unwrap();
    std::fs::write(b.0.join(".grok/auth.json"), "x").unwrap();
    std::fs::write(b.0.join(".grok/config.toml"), "mine").unwrap();
    tool(&b.0, "grok", "q=$(cat /dev/stdin); saw=\"$(cd ~; ls; ls .grok; ls .grok/hooks; head -1 .grok/config.toml)\"\nsaw=$(echo $saw)\nprintf '{\"type\":\"assistant\",\"timestamp_ms\":1,\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"%s\"}]}}\\n' \"$saw\"\necho '{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"again\"}]}}'");
    let out = lines(run(&b.0, &["ask", "grok:grok-1"], "Hi"));
    let said = out[1]["text"].as_str().unwrap();
    assert!(said.contains("auth.json") && said.ends_with("[managed_mcps]"), "{said}");
    assert!(!said.contains("secret") && !said.split(' ').any(|w| w == "h"), "{said}");
    assert_eq!(out[2]["type"], "done");
}

#[test]
fn grok_is_not_heard_twice() {
    let works = Command::new("bwrap").args(["--ro-bind", "/", "/", "--unshare-all", "true"]).status();
    if !works.is_ok_and(|s| s.success()) {
        return eprintln!("no bwrap here");
    }
    let b = boxed("twice", "", "");
    std::fs::create_dir_all(b.0.join(".grok")).unwrap();
    std::fs::write(b.0.join(".grok/config.toml"), "").unwrap();
    tool(&b.0, "grok", "s() { printf '{\"type\":\"assistant\",\"timestamp_ms\":1,\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"%s\"}]}}\\n' \"$1\"; }\ns 'I '; s look.; s 'I look.'; s It; s ' is.'; s 'It is.'");
    let id = lines(run(&b.0, &["ask", "grok:grok-1"], "Hi"))[0]["chat"].as_str().unwrap().to_string();
    let chat = &lines(run(&b.0, &["chat", &id], ""))[0];
    assert_eq!(chat["messages"][1]["text"], "I look.\n\nIt is.");
}

#[test]
fn every_model_of_every_tool_is_listed() {
    let b = boxed("models", "", "printf 'openrouter/a/paid-1\\nopenrouter/b/x:free\\nopencode/big-pickle\\n'");
    tool(&b.0, "agy", "echo Fetching >&2; printf 'gem-low\\tGem (Low)\\n'");
    let v = &lines(run(&b.0, &["ais", "new"], ""))[0];
    let ids: Vec<_> = v["ais"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["claude:haiku", "claude:sonnet", "claude:opus", "claude:fable", "opencode:openrouter/b/x:free",
        "opencode:openrouter/a/paid-1", "opencode:opencode/big-pickle", "agy:gem-low"]);
    assert_eq!(v["ais"][7]["name"], "Gem (Low)");
    assert_eq!(v["ais"][7]["tool"], "Antigravity");
    assert_eq!(&lines(run(&b.0, &["ais"], ""))[0]["ais"], &v["ais"]);
}

#[test]
fn the_guide_goes_along_only_when_it_fits() {
    let b = boxed("guide", "cat >$T/asked; echo '{\"type\":\"result\",\"is_error\":false}'", "");
    std::fs::create_dir_all(b.0.join("skills/toren")).unwrap();
    std::fs::write(b.0.join("skills/toren/update.md"), "# Updates\nHow this system is kept up to date, in one step.\n\
        ## Going back\n`toren rollback` puts back the version from before an update.\n").unwrap();
    std::fs::write(b.0.join("skills/toren/control.md"), "# Undo an update by clicking\nThis page is for agents that act on the computer.\n").unwrap();
    let asked = |question| {
        let id = lines(run(&b.0, &["ask", "claude:haiku"], question))[0]["chat"].as_str().unwrap().to_string();
        let saved = lines(run(&b.0, &["chat", &id], "")).remove(0).to_string();
        assert!(!saved.contains("toren rollback"), "the guide is not part of the chat");
        std::fs::read_to_string(b.0.join("asked")).unwrap()
    };
    let with = asked("How do I undo an update?");
    assert!(with.contains("toren rollback") && !with.contains("clicking") && with.ends_with("How do I undo an update?"));
    assert!(!asked("Write a poem about rain").contains("<guide>"));
}

#[test]
fn the_panel_comes_with_the_program() {
    let b = boxed("panel", "", "");
    // no panel runs yet, so the first call fails and the second shows it
    tool(&b.0, "quickshell", "[ \"$1\" != ipc ] || exit 1\necho \"$@\" >$T/opened; ls \"$(dirname \"$2\")\" >$T/files");
    let status = Command::new(env!("CARGO_BIN_EXE_toren-assistant"))
        .env("PATH", format!("{}:/usr/bin:/bin", b.0.join("bin").display()))
        .env("XDG_RUNTIME_DIR", &b.0)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(std::fs::read_to_string(b.0.join("opened")).unwrap().trim().ends_with("toren-assistant/panel/shell.qml"));
    let files = std::fs::read_to_string(b.0.join("files")).unwrap();
    for entry in std::fs::read_dir("panel").unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(name.ends_with(".mjs") || files.lines().any(|f| f == name), "{name} is not in the program");
    }
}
