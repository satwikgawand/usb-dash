//! `usb-dash hook`: Claude Code runs this for each hook event, with the event on stdin.
//! It must never disturb Claude Code: always success, about 1 s at most, and no output. Only a
//! permission request may wait for an answer from the iPad, and then print it.
use crate::procs;
use serde_json::{Value, json};
use std::{env, fs, hash::{DefaultHasher, Hash, Hasher}, io::{Read, Write}, net::{SocketAddr, TcpStream}, path::{Path, PathBuf}, time::Duration};

pub fn runtime_dir() -> PathBuf {
    let base = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| env::temp_dir().join("usb-dash-user"));
    base.join("usb-dash")
}

fn file_name(p: &str) -> &str {
    Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p)
}

pub fn words(event: &Value) -> (String, String) {
    let tool = event["tool_name"].as_str().unwrap_or("a tool");
    let input = &event["tool_input"];
    let get = |k: &str| input[k].as_str().unwrap_or("");
    let first = |k: &str| get(k).trim().lines().next().unwrap_or("").to_string();
    match tool {
        "Bash" => (format!("Wants to run {}", first("command")), format!("Ran {}", first("command"))),
        "Edit" | "MultiEdit" | "Write" => (format!("Wants to edit {}", file_name(get("file_path"))), format!("Edited {}", file_name(get("file_path")))),
        "NotebookEdit" => (format!("Wants to edit {}", file_name(get("notebook_path"))), format!("Edited {}", file_name(get("notebook_path")))),
        "Read" => (format!("Wants to read {}", file_name(get("file_path"))), format!("Read {}", file_name(get("file_path")))),
        "Grep" | "Glob" => ("Wants to search files".into(), "Searched files".into()),
        "WebFetch" => { let host = get("url").split('/').nth(2).unwrap_or("a page"); (format!("Wants to open {host}"), format!("Read {host}")) }
        "WebSearch" => ("Wants to search the web".into(), "Searched the web".into()),
        "ExitPlanMode" => ("The plan is ready to read".into(), "Plan approved".into()),
        "AskUserQuestion" => { let q = input["questions"][0]["question"].as_str().unwrap_or("Has a question for you"); (q.into(), "Got your answer".into()) }
        t => { let t = t.strip_prefix("mcp__").unwrap_or(t).replace("__", " "); (format!("Wants to use {t}"), format!("Used {t}")) }
    }
}

/// The same for the question and for the finished tool. The event has no shared ID for them.
fn key(event: &Value) -> String {
    let input = &event["tool_input"];
    let detail = ["command", "file_path", "notebook_path", "url"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
    let mut h = DefaultHasher::new();
    (event["agent_id"].as_str().unwrap_or(""), event["tool_name"].as_str().unwrap_or(""), detail).hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Claude Code event to status report. None means: nothing to show.
fn report(e: &Value) -> Option<Value> {
    let kind = e["hook_event_name"].as_str()?;
    let from_helper = e["agent_id"].is_string();
    let mut r = match kind {
        "PermissionRequest" => json!({"state": "needs", "key": key(e), "doing": words(e).0, "command": e["tool_input"]["command"].as_str().filter(|_| e["tool_name"] == "Bash")}),
        "PostToolUse" | "PostToolUseFailure" => json!({"state": "working", "key": key(e), "doing": words(e).1}),
        _ if from_helper => return None,
        // Compaction also sends SessionStart, in the middle of the work.
        "SessionStart" if e["source"] == "compact" => json!({"state": "ready", "only": "new"}),
        "SessionStart" => json!({"state": "ready", "doing": "No task yet"}),
        "UserPromptSubmit" => json!({"state": "working", "doing": "Thinking"}),
        "Stop" => json!({"state": "done"}),
        "StopFailure" => json!({"state": "needs", "doing": format!("Stopped: {}", e["error"].as_str().unwrap_or("error").replace('_', " "))}),
        "Interrupt" => json!({"state": "ready", "doing": "Stopped by you"}),
        "SessionEnd" => json!({"state": "end"}),
        "Notification" => match e["notification_type"].as_str()? {
            "permission_prompt" => json!({"state": "needs", "doing": "Needs your permission"}),
            "agent_needs_input" | "elicitation_dialog" | "elicitation_url_dialog" => json!({"state": "needs", "doing": "Has a question for you"}),
            "elicitation_complete" | "elicitation_response" => json!({"state": "working", "key": "answered", "doing": "Got your answer"}),
            "idle_prompt" => json!({"state": "done", "only": "working"}),
            _ => return None,
        },
        _ => return None,
    };
    r["id"] = e["session_id"].as_str()?.into();
    r["log"] = e["transcript_path"].clone();
    Some(r)
}

fn where_am_i(r: &mut Value, cwd: &str) {
    let var = |k: &str| env::var(k).ok().filter(|v| !v.is_empty());
    // The folder the session started in. `cwd` changes while Claude works.
    let dir = var("CLAUDE_PROJECT_DIR").unwrap_or_else(|| cwd.into());
    r["name"] = if var("HOME").as_deref() == Some(dir.trim_end_matches('/')) { "home".into() } else { file_name(&dir).into() };
    if let Some(p) = procs::ancestors(std::process::id()).iter().find(|p| p.name == "claude") {
        r["pid"] = p.pid.into();
    }
    if let Some(pane) = var("HERDR_PANE_ID") {
        r["pane"] = json!({"herdr": {"pane": pane}});
    } else if let (Some(t), Some(pane)) = (var("TMUX"), var("TMUX_PANE")) {
        r["pane"] = json!({"tmux": {"socket": t.split(',').next(), "pane": pane}});
    }
}

fn post(url: &str, body: &str, wait: Duration) -> Option<String> {
    let (host, path) = url.trim().strip_prefix("http://")?.split_once('/')?;
    let addr: SocketAddr = host.parse().ok()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(300))).ok()?;
    s.set_read_timeout(Some(wait)).ok()?;
    write!(s, "POST /{path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).ok()?;
    // Wait for the answer, so events arrive in order.
    let mut out = String::new();
    s.take(4096).read_to_string(&mut out).ok()?;
    let (head, body) = out.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.1 200").then(|| body.trim().into())
}

/// Characters that hide or reorder text must not hide a part of a command.
fn visible(s: &str) -> String {
    let mut out = String::new();
    for c in s.replace("\r\n", "\n").chars() {
        let hidden = c != '\n' && (c.is_control() || (c != ' ' && c.is_whitespace())) || matches!(c as u32,
            0xAD | 0x34F | 0x61C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F
            | 0x2800 | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFC | 0xE000..=0xF8FF | 0xE0000..=0x10FFFF);
        if hidden { out.extend(c.escape_unicode()) } else { out.push(c) }
    }
    out
}

/// Everything the tool gets, so nothing can be allowed without being seen.
fn question(e: &Value, report: &Value) -> Option<Value> {
    let tool = e["tool_name"].as_str()?;
    // These need a real answer, not a yes.
    if ["AskUserQuestion", "ExitPlanMode"].contains(&tool) { return None; }
    let input = e["tool_input"].as_object()?;
    let mut text = String::new();
    for (k, v) in input.iter().filter(|(k, _)| tool != "Bash" || !["description", "timeout"].contains(&k.as_str())) {
        let v = v.as_str().map_or_else(|| v.to_string(), String::from);
        if !(tool == "Bash" && k == "command") { text += k; text += if v.contains('\n') { ":\n" } else { ": " }; }
        text += &v;
        text.push('\n');
    }
    let text = visible(text.trim_end_matches('\n'));
    let what = if tool == "Bash" { "wants to run a command".into() } else { visible(&format!("wants to use {tool}")) };
    let folder = visible(e["cwd"].as_str().unwrap_or("?"));
    Some(json!({"report": report, "what": what, "folder": folder, "text": text.chars().take(3000).collect::<String>(), "whole": text.chars().count() <= 3000}))
}

/// What Claude Code expects as the answer. Anything else than a clear yes or no is no decision.
fn decision(answer: &str) -> Option<Value> {
    let d = match answer {
        "allow" => json!({"behavior": "allow"}),
        "deny" => json!({"behavior": "deny", "message": "The user denied this on the USB dash."}),
        _ => return None,
    };
    Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": d}}))
}

pub fn run() {
    let mut text = Vec::new();
    let _ = std::io::stdin().take(32 << 20).read_to_end(&mut text);
    let Ok(url) = fs::read_to_string(runtime_dir().join("url")) else { return }; // the dash is off
    let Ok(event) = serde_json::from_slice::<Value>(&text) else { return };
    if let Some(mut r) = report(&event) {
        where_am_i(&mut r, event["cwd"].as_str().unwrap_or(""));
        for k in ["doing", "command"] {
            if let Some(s) = r[k].as_str() { r[k] = s.chars().take(2000).collect::<String>().into(); }
        }
        let asks = if event["hook_event_name"] == "PermissionRequest" { question(&event, &r) } else { None };
        match asks {
            Some(q) => {
                let answer = post(&url.replacen("/status/", "/ask/", 1), &q.to_string(), Duration::from_secs(23));
                if let Some(d) = answer.and_then(|a| decision(&a)) { println!("{d}"); }
            }
            None => { let _ = post(&url, &r.to_string(), Duration::from_millis(500)); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, more: Value) -> Value {
        let mut e = json!({"session_id": "s", "hook_event_name": kind});
        e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        e
    }

    #[test]
    fn a_question_and_its_result_share_a_key() {
        let t = |c: &str| json!({"tool_name": "Bash", "tool_input": {"command": c, "description": "x"}});
        let ask = report(&ev("PermissionRequest", t("cargo test\nls"))).unwrap();
        assert_eq!((ask["state"].as_str(), ask["doing"].as_str(), ask["command"].as_str()), (Some("needs"), Some("Wants to run cargo test"), Some("cargo test\nls")));
        assert_eq!(report(&ev("PostToolUse", t("cargo test\nls"))).unwrap()["key"], ask["key"]);
        assert_eq!(report(&ev("PostToolUseFailure", t("cargo test\nls"))).unwrap()["key"], ask["key"]);
        assert_ne!(report(&ev("PostToolUse", t("ls"))).unwrap()["key"], ask["key"]);
    }

    #[test]
    fn answers_change_the_input_but_not_the_key() {
        let a = report(&ev("PermissionRequest", json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Which one?"}]}}))).unwrap();
        let b = report(&ev("PostToolUse", json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [], "answers": {"Which one?": "A"}}}))).unwrap();
        assert_eq!((a["key"].clone(), a["doing"].as_str()), (b["key"].clone(), Some("Which one?")));
    }

    #[test]
    fn a_question_shows_everything() {
        let q = |tool: &str, input: Value| question(&ev("PermissionRequest", json!({"tool_name": tool, "cwd": "/w", "tool_input": input})), &json!({}));
        let b = q("Bash", json!({"command": "ls\nrm -rf x", "description": "List files", "dangerouslyDisableSandbox": true})).unwrap();
        assert_eq!((b["text"].as_str(), b["whole"].as_bool(), b["folder"].as_str()), (Some("ls\nrm -rf x\ndangerouslyDisableSandbox: true"), Some(true), Some("/w")));
        let w = q("Edit", json!({"file_path": "/a", "old_string": "x", "new_string": "y\nz"})).unwrap();
        assert_eq!((w["text"].as_str(), w["what"].as_str()), (Some("file_path: /a\nold_string: x\nnew_string:\ny\nz"), Some("wants to use Edit")));
        assert_eq!(q("Bash", json!({"command": "x".repeat(3001)})).unwrap()["whole"], false);
        assert!(q("AskUserQuestion", json!({})).is_none() && q("ExitPlanMode", json!({})).is_none());
        assert_eq!(visible("a\u{202e}b\tc\u{200b}\r\u{a0}é\n"), "a\\u{202e}b\\u{9}c\\u{200b}\\u{d}\\u{a0}é\n");
        assert_eq!((decision(""), decision("allowed"), decision("ALLOW")), (None, None, None));
        assert_eq!(decision("deny").unwrap()["hookSpecificOutput"]["decision"]["behavior"], "deny");
    }

    #[test]
    fn events_map_to_states() {
        let st = |k: &str, m: Value| report(&ev(k, m)).map(|r| r["state"].as_str().unwrap().to_string());
        for (kind, more, want) in [
            ("SessionStart", json!({"source": "startup"}), Some("ready")), ("UserPromptSubmit", json!({"prompt": "private"}), Some("working")),
            ("Stop", json!({}), Some("done")), ("StopFailure", json!({"error": "rate_limit"}), Some("needs")), ("Interrupt", json!({}), Some("ready")),
            ("SessionEnd", json!({}), Some("end")), ("Notification", json!({"notification_type": "permission_prompt"}), Some("needs")),
            ("Notification", json!({"notification_type": "idle_prompt"}), Some("done")), ("Notification", json!({"notification_type": "auth_success"}), None),
            ("SessionStart", json!({"source": "startup", "agent_id": "h"}), None), ("Stop", json!({"agent_id": "h"}), None), ("PreCompact", json!({}), None),
        ] {
            assert_eq!(st(kind, more.clone()).as_deref(), want, "{kind} {more}");
        }
        assert!(!report(&ev("UserPromptSubmit", json!({"prompt": "private"}))).unwrap().to_string().contains("private"));
        assert_eq!(report(&json!({})), None);
    }
}
