//! How much of each AI is left. Only the tools' own reports are asked, which
//! costs nothing; their keys and sign-ins are never read here.

use crate::ai::{self, Tool, TOOLS};
use crate::{chats, models, own, rpc};
use serde_json::{json, Value};

fn percent(v: f64) -> f64 {
    v.clamp(0.0, 100.0)
}

/// `resets` is a time: ISO, or milliseconds; `when` is one that is already text.
fn limit(name: &str, used: f64, resets: Value) -> Value {
    json!({"name": name, "used": percent(used), "resets": resets})
}

fn signed_out() -> Value {
    json!({"state": "signin"})
}

fn note(text: &str) -> Value {
    json!({"note": text})
}

fn silent() -> Value {
    note("No answer. Is the internet on?")
}

/// Claude Code says it in words only.
fn claude(text: &str) -> Value {
    let said: Value = serde_json::from_str(text).unwrap_or_default();
    let said = said["result"].as_str().unwrap_or("");
    let limits: Vec<Value> = said
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(": ")?;
            let used = rest.split_once("% used")?.0.trim().parse().ok()?;
            let name = match name.trim() {
                "Current session" => "5 hours".into(),
                "Current week (all models)" => "Week".into(),
                other => other.replace("Current week (", "Week · ").replace(')', ""),
            };
            let mut one = limit(&name, used, Value::Null);
            if let Some((_, when)) = rest.split_once("resets ") {
                one["when"] = json!(when.split(" (").next().unwrap_or(when).trim());
            }
            Some(one)
        })
        .collect();
    let low = said.to_lowercase();
    if !limits.is_empty() {
        json!({"limits": limits})
    } else if low.contains("/login") || low.contains("log in") || low.contains("logged in") {
        signed_out()
    } else if said.is_empty() {
        silent()
    } else {
        note(said.lines().next().unwrap_or(""))
    }
}

fn antigravity(text: &str) -> Value {
    if text.contains("Authentication required") {
        return signed_out();
    }
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let mut limits = Vec::new();
    for group in v["command"]["data"]["groups"].as_array().into_iter().flatten() {
        let mut windows: Vec<&Value> = group["buckets"].as_array().into_iter().flatten().collect();
        windows.sort_by_key(|b| b["window"] != "5h");
        for b in windows {
            let Some(left) = b["remaining_fraction"].as_f64() else { continue };
            let window = match b["window"].as_str().unwrap_or("") {
                "5h" => "5 hours",
                "weekly" => "Week",
                _ => b["name"].as_str().unwrap_or("Limit"),
            };
            let group = group["name"].as_str().unwrap_or("").trim_end_matches(" Models");
            limits.push(limit(&format!("{window} · {group}"), (1.0 - left) * 100.0, b["reset_time"].clone()));
        }
    }
    if limits.is_empty() { silent() } else { json!({"limits": limits}) }
}

fn grok(text: &str) -> Value {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let Some(used) = v["usedPercent"].as_f64() else {
        return if text.contains("Not signed in") { signed_out() } else { note("Open Grok and type /usage to see it.") };
    };
    let name = match v["period"].as_str().unwrap_or("") {
        "weekly" => "Week",
        "monthly" => "Month",
        "daily" => "Day",
        _ => "Limit",
    };
    let extra = &v["payAsYouGo"];
    let spent = format!("${:.2}", extra["usedCents"].as_f64().unwrap_or(0.0) / 100.0);
    let mut out = json!({"plan": v["plan"], "limits": [limit(name, used, v["resetsAt"].clone())]});
    match extra["mode"].as_str() {
        Some("unlimited") => {
            out["note"] = json!(format!("Pay as you go is on and has no top: after the limit it costs real money. {spent} so far."));
            out["alert"] = json!(true);
        }
        Some("off" | "disabled" | "none") | None => {}
        Some(_) => out["note"] = json!(format!("Pay as you go is on: {spent} so far.")),
    }
    out
}

fn codex(v: &Value) -> Value {
    if let Some(error) = v["error"].as_str() {
        return if error.contains("authentication") { signed_out() } else { silent() };
    }
    let all = v["rateLimitsByLimitId"].as_object().filter(|all| !all.is_empty());
    let all: Vec<&Value> = all.map_or_else(|| vec![&v["rateLimits"]], |all| all.values().collect());
    let mut limits = Vec::new();
    for one in &all {
        for w in [&one["primary"], &one["secondary"]] {
            let Some(used) = w["usedPercent"].as_f64() else { continue };
            let mut name = match w["windowDurationMins"].as_u64() {
                Some(m) if m < 1440 => format!("{} hours", (m + 30) / 60),
                Some(10080) => "Week".into(),
                Some(m) if m >= 40000 => "Month".into(),
                Some(m) => format!("{} days", (m + 720) / 1440),
                None => "Limit".into(),
            };
            if let Some(of) = one["limitName"].as_str().filter(|_| all.len() > 1) {
                name = format!("{name} · {of}");
            }
            limits.push(limit(&name, used, json!(w["resetsAt"].as_i64().map(|s| s * 1000))));
        }
    }
    let main = &v["rateLimits"];
    if !main.is_object() {
        return silent();
    }
    let mut out = json!({"limits": limits});
    if let Some(plan) = main["planType"].as_str().filter(|p| *p != "unknown") {
        out["plan"] = json!(models::capital(&plan.replace('_', " ")));
    }
    if let Some(balance) = main["credits"]["balance"].as_str().filter(|_| main["credits"]["hasCredits"] == true) {
        out["note"] = json!(format!("Extra credits: {balance}"));
    }
    out
}

fn copilot(v: &Value) -> Value {
    if let Some(error) = v["error"].as_str() {
        return if error.to_lowercase().contains("authenticat") { signed_out() } else { silent() };
    }
    let mut limits = Vec::new();
    for (name, q) in v["quotaSnapshots"].as_object().into_iter().flatten() {
        let Some(left) = q["remainingPercentage"].as_f64().filter(|_| q["isUnlimitedEntitlement"] != true) else { continue };
        let name = match name.as_str() {
            "premium_interactions" => "Month".into(),
            "chat" => "Chat".into(),
            other => other.replace('_', " "),
        };
        let mut one = limit(&name, 100.0 - left, q["resetDate"].clone());
        if let (Some(used), Some(of)) = (q["usedRequests"].as_f64(), q["entitlementRequests"].as_f64().filter(|n| *n > 0.0)) {
            one["count"] = json!(format!("{used:.0} of {of:.0}"));
        }
        limits.push(one);
    }
    if limits.is_empty() { note("Open Copilot and type /usage to see it.") } else { json!({"limits": limits}) }
}

/// Of the companies behind OpenCode only its own says what is left.
fn opencode(text: &str, signed_in: &str) -> Value {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let mut limits = Vec::new();
    for (key, name) in [("rolling", "5 hours"), ("weekly", "Week"), ("monthly", "Month")] {
        let one = &v["data"]["go"][key];
        if let Some(used) = one["percent"].as_f64() {
            limits.push(limit(&format!("{name} · Go"), used, one["resetsAt"].clone()));
        }
    }
    let mut out = json!({"limits": limits});
    if signed_in.contains("OpenRouter") {
        out["note"] = json!("Models marked Free cost nothing. OpenRouter shows its credit only on its website.");
        out["link"] = json!("https://openrouter.ai/settings/credits");
    } else if limits_empty(&out) {
        out["note"] = json!("It does not say. Look on the website of the AI company you connected.");
    }
    out
}

fn limits_empty(v: &Value) -> bool {
    v["limits"].as_array().is_none_or(Vec::is_empty)
}

fn of(tool: Tool) -> Value {
    let mut out = match tool {
        Tool::Claude => claude(&models::output(tool, &[
            "-p", "/usage", "--safe-mode", "--tools", "", "--no-session-persistence", "--output-format", "json",
        ])),
        Tool::Antigravity => antigravity(&models::said(tool, &["--no-server", "--output-format", "json", "-p", "/usage"])),
        Tool::Grok => grok(&models::said(tool, &["usage", "--json"])),
        Tool::Codex => codex(&rpc::codex(&["account/rateLimits/read"]).pop().unwrap_or_default()),
        Tool::Copilot => copilot(&rpc::copilot(&["account.getQuota"]).pop().unwrap_or_default()),
        Tool::OpenCode => opencode(
            &models::output(tool, &["api", "--standalone", "experimental.usage.limits"]),
            &models::output(tool, &["auth", "list", "--standalone"]),
        ),
        Tool::Gemini => note("It does not say here. Open Gemini CLI and type /stats."),
        // asked in ask_all, one by one
        Tool::Own => Value::Null,
        Tool::Ollama => note(if ai::ollama(None) == ai::ollama(std::env::var("OLLAMA_HOST").ok()) {
            "No limit: it runs on this laptop."
        } else {
            "No limit: it runs on your own computer."
        }),
    };
    out["tool"] = json!(tool.name());
    out["program"] = json!(tool.program());
    out
}

/// What was said last time, to show until the new answers are there.
pub fn saved() -> Value {
    let text = std::fs::read_to_string(chats::state().join("usage.json")).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_else(|_| json!({"time": 0, "usage": []}))
}

pub fn ask_all() -> Value {
    let asked: Vec<_> =
        TOOLS.into_iter().filter(|t| t.here() && *t != Tool::Own).map(|tool| std::thread::spawn(move || of(tool))).collect();
    let own = std::thread::spawn(own::usage);
    let mut all: Vec<Value> = asked.into_iter().filter_map(|a| a.join().ok()).collect();
    all.extend(own.join().unwrap_or_default());
    let all = json!({"time": models::now() * 1000, "usage": all});
    models::keep("usage.json", &all);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_is_understood() {
        let said = "You are currently using your subscription to power your Claude Code usage\n\nCurrent session: 6% used · 1h 25m of 5h · resets Dec 27, 5:40pm (Asia/Kolkata)\nCurrent week (all models): 32% used · resets Dec 31, 4:30am (Asia/Kolkata)\nCurrent week (Opus): 1% used\n\n  90%  Start fresh";
        let v = claude(&json!({"result": said}).to_string());
        assert_eq!(v["limits"], json!([
            {"name": "5 hours", "used": 6.0, "resets": null, "when": "Dec 27, 5:40pm"},
            {"name": "Week", "used": 32.0, "resets": null, "when": "Dec 31, 4:30am"},
            {"name": "Week · Opus", "used": 1.0, "resets": null}]));
        assert_eq!(claude(&json!({"result": "Not logged in · Please run /login"}).to_string())["state"], "signin");
        assert!(claude("").get("limits").is_none());
    }

    #[test]
    fn antigravity_says_what_is_left_and_not_what_is_used() {
        let v = antigravity(&json!({"command": {"data": {"groups": [{"name": "Gemini Models", "buckets": [
            {"window": "weekly", "remaining_fraction": 0.75, "reset_time": "T"}, {"window": "5h", "remaining_fraction": 1.0}]}]}}}).to_string());
        assert_eq!(v["limits"][0]["name"], "5 hours · Gemini");
        assert_eq!(v["limits"][1], json!({"name": "Week · Gemini", "used": 25.0, "resets": "T"}));
        assert_eq!(antigravity("Authentication required. Please")["state"], "signin");
    }

    #[test]
    fn grok_warns_of_real_money() {
        let v = grok(r#"{"plan":"Premium","period":"weekly","usedPercent":0.2,"resetsAt":"T","payAsYouGo":{"mode":"unlimited","usedCents":250}}"#);
        assert_eq!((&v["plan"], &v["alert"], &v["limits"][0]["name"]), (&json!("Premium"), &json!(true), &json!("Week")));
        assert!(v["note"].as_str().unwrap().contains("$2.50"));
        assert_eq!(grok("Error: Not signed in.")["state"], "signin");
    }

    #[test]
    fn codex_windows_get_names() {
        let v = codex(&json!({"rateLimits": {"planType": "plus", "credits": {"hasCredits": true, "unlimited": false, "balance": "12"},
            "primary": {"usedPercent": 40, "windowDurationMins": 300, "resetsAt": 10}, "secondary": {"usedPercent": 140, "windowDurationMins": 10080}}}));
        assert_eq!(v["limits"], json!([{"name": "5 hours", "used": 40.0, "resets": 10000}, {"name": "Week", "used": 100.0, "resets": null}]));
        assert_eq!((v["plan"].as_str(), v["note"].as_str()), (Some("Plus"), Some("Extra credits: 12")));
        assert_eq!(codex(&json!({"error": "codex account authentication required to read rate limits"}))["state"], "signin");
        assert_eq!(codex(&Value::Null), silent());
    }

    #[test]
    fn opencode_points_to_who_knows() {
        let v = opencode(r#"{"data":null}"#, "OpenRouter  OpenRouter  stored");
        assert!(v["link"].as_str().unwrap().starts_with("https://openrouter.ai/") && limits_empty(&v));
        let v = opencode(r#"{"data":{"go":{"rolling":{"percent":5,"resetsAt":7}}}}"#, "");
        assert_eq!(v, json!({"limits": [{"name": "5 hours · Go", "used": 5.0, "resets": 7}]}));
    }

    #[test]
    fn copilot_counts_what_was_used() {
        let v = copilot(&json!({"quotaSnapshots": {"chat": {"isUnlimitedEntitlement": true, "remainingPercentage": 100},
            "premium_interactions": {"entitlementRequests": 300, "usedRequests": 30, "remainingPercentage": 90.0, "resetDate": "T"}}}));
        assert_eq!(v["limits"], json!([{"name": "Month", "used": 10.0, "resets": "T", "count": "30 of 300"}]));
        assert_eq!(copilot(&json!({"error": "Not authenticated. Please"}))["state"], "signin");
    }
}
