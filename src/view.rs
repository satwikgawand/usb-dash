//! Text screens on the iPad: what one agent wrote last, and the current tmux window. Read-only.
use crate::{actions::{self, output}, agents::{Agents, Pane}, hook, hub::Hub};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, io::{Read, Seek, SeekFrom}, path::Path, time::Duration};
use tokio::{sync::watch, time::sleep};

const TAIL: u64 = 1 << 20;
const MAX_TEXT: usize = 6000;

#[derive(Clone, PartialEq)]
pub enum View { Off, Agent(String), Term, /** For stats.rs. */ System }

/// The end of a text, without control characters and empty lines at the end.
fn tail(text: &str) -> String {
    let clean: String = text.trim_end().chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    let skip = clean.chars().count().saturating_sub(MAX_TEXT);
    clean.chars().skip(skip).collect()
}

/// The agent's own words and the tools it used, from a Claude Code transcript.
fn transcript(file: &Path) -> Option<String> {
    let mut f = fs::File::open(file).ok()?;
    let len = f.metadata().ok().filter(|m| m.is_file())?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = vec![];
    f.take(TAIL).read_to_end(&mut bytes).ok()?;
    let mut parts: Vec<(Option<String>, String, String)> = vec![]; // tool ID, text, text while there is no result
    let mut results = HashMap::new();
    // The first line can be cut off. It then fails to parse and is skipped.
    for e in bytes.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice::<Value>(l).ok()) {
        if e["isSidechain"] == true { continue; }
        for c in e["message"]["content"].as_array().into_iter().flatten() {
            match (e["type"].as_str(), c["type"].as_str()) {
                (Some("assistant"), Some("text")) => parts.push((None, c["text"].as_str().unwrap_or("").trim().into(), String::new())),
                (Some("assistant"), Some("tool_use")) => {
                    let (wants, did) = hook::words(&json!({"tool_name": c["name"], "tool_input": c["input"]}));
                    parts.push((Some(c["id"].as_str().unwrap_or("").into()), did, wants));
                }
                (Some("user"), Some("tool_result")) => { results.insert(c["tool_use_id"].as_str().unwrap_or("").to_string(), c["is_error"] == true); }
                _ => {}
            }
        }
    }
    let lines: Vec<String> = parts.into_iter().map(|(id, text, wants)| match id.map(|id| results.get(&id)) {
        None => text,
        Some(None) => format!("> {wants}"),
        Some(Some(false)) => format!("> {text}"),
        Some(Some(true)) => format!("> {wants} (failed or denied)"),
    }).collect();
    Some(tail(&lines.join("\n\n")))
}

async fn agent(agents: &Agents, id: &str) -> Value {
    let Some(a) = agents.find(id) else { return json!({"kind": "agent", "id": id, "title": "Agent", "text": "This agent has ended.", "tabs": []}) };
    let text = match (&a.log, &a.pane) {
        (Some(log), _) => transcript(Path::new(log)),
        (None, Some(Pane::Tmux { socket, pane })) => output("tmux", &["-S", socket, "capture-pane", "-p", "-J", "-t", pane]).await.map(|t| tail(&t)),
        _ => None,
    };
    let text = text.unwrap_or_else(|| "No output to show for this agent yet.".into());
    json!({"kind": "agent", "id": id, "title": a.name, "text": if text.is_empty() { "Nothing written yet.".into() } else { text }, "tabs": []})
}

/// The windows of the tmux session that was used last.
fn windows(list: &str) -> Vec<(String, String, bool, String)> {
    let all: Vec<Vec<&str>> = list.lines().map(|l| l.splitn(7, ' ').collect()).filter(|l: &Vec<&str>| l.len() == 7).collect();
    let Some(session) = all.iter().max_by_key(|l| l[0].parse::<u64>().unwrap_or(0)).map(|l| l[1]) else { return vec![] };
    all.iter().filter(|l| l[1] == session).map(|l| (l[2].into(), format!("{} {}", l[4], l[6]).chars().take(10).collect(), l[3] == "1", l[5].into())).collect()
}

async fn tmux_windows() -> Vec<(String, String, bool, String)> {
    let format = "#{session_activity} #{session_id} #{window_id} #{window_active} #{window_index} #{pane_id} #{window_name}";
    windows(&output("tmux", &["list-windows", "-a", "-F", format]).await.unwrap_or_default())
}

async fn term() -> Value {
    let list = tmux_windows().await;
    let text = match list.iter().find(|w| w.2) {
        Some(w) => output("tmux", &["capture-pane", "-p", "-J", "-t", &w.3]).await.map(|t| tail(&t)).unwrap_or_default(),
        None => "tmux is not running. Open it on the laptop, and it shows up here.".into(),
    };
    // Six tabs fit. Keep the active one.
    let at = list.iter().position(|w| w.2).unwrap_or(0);
    let tabs: Vec<Value> = list.iter().skip(at.saturating_sub(5)).take(6).map(|w| json!({"id": w.0, "label": w.1, "on": w.2})).collect();
    json!({"kind": "term", "id": "", "title": "Term", "text": text, "tabs": tabs})
}

/// `id` is one of the tabs shown now. Anything else does nothing.
pub async fn select(hub: &Hub, id: &str) -> Result<(), &'static str> {
    let known = hub.get("view").is_some_and(|v| v["tabs"].as_array().is_some_and(|t| t.iter().any(|t| t["id"] == id)));
    if !known { return Ok(()); }
    if actions::locked().await { return Err("The laptop is locked"); }
    output("tmux", &["select-window", "-t", id]).await;
    Ok(())
}

/// Shows tmux on the laptop: its window if there is one, or a new one.
pub async fn open_term() -> Result<(), &'static str> {
    if let Some(w) = tmux_windows().await.into_iter().find(|w| w.2)
        && let Some(socket) = output("tmux", &["display-message", "-p", "#{socket_path}"]).await {
        match actions::focus(None, Some(Pane::Tmux { socket: socket.trim().into(), pane: w.3 })).await {
            Err("No window found") => {}
            done => return done,
        }
    }
    actions::launch("omarchy-launch-terminal-tmux").await
}

pub async fn watch(hub: Hub, agents: Agents, mut wanted: watch::Receiver<View>) {
    loop {
        let view = wanted.borrow_and_update().clone();
        // Nobody reads this behind the idle clock.
        let text = matches!(view, View::Agent(_) | View::Term);
        if !text || hub.get("idle") != Some(Value::Bool(true)) {
            let mut now = match &view {
                View::Off | View::System => Value::Null,
                View::Agent(id) => agent(&agents, id).await,
                View::Term => term().await,
            };
            if !now.is_null() && actions::locked().await {
                (now["text"], now["tabs"]) = ("The laptop is locked.".into(), json!([]));
            }
            hub.set("view", now);
        }
        tokio::select! {
            _ = sleep(Duration::from_secs(1)), if text => {}
            r = wanted.changed() => if r.is_err() { return },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_shows_words_and_tools_only() {
        let file = std::env::temp_dir().join(format!("dash-log-{}.jsonl", std::process::id()));
        let line = |side: bool, c: Value| json!({"type": "assistant", "isSidechain": side, "message": {"content": c}}).to_string();
        fs::write(&file, ["cut off\"}".to_string(), json!({"type": "user", "message": {"content": "my prompt"}}).to_string(),
            line(false, json!([{"type": "thinking", "thinking": "secret"}])), line(true, json!([{"type": "text", "text": "helper"}])),
            line(false, json!([{"type": "tool_use", "id": "1", "name": "Bash", "input": {"command": "ls -la\nx"}}, {"type": "tool_use", "id": "2", "name": "Bash", "input": {"command": "rm x"}}, {"type": "tool_use", "id": "3", "name": "Bash", "input": {"command": "pwd"}}])),
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "1", "content": "private"}, {"type": "tool_result", "tool_use_id": "2", "is_error": true}]}}).to_string(), line(false, json!([{"type": "text", "text": "All\x1b[31m done.\n"}]))].join("\n")).unwrap();
        assert_eq!(transcript(&file).unwrap(), "> Ran ls -la\n\n> Wants to run rm x (failed or denied)\n\n> Wants to run pwd\n\nAll[31m done.");
        fs::remove_file(&file).unwrap();
        assert_eq!(transcript(&file), None);
        assert_eq!(tail(&"é".repeat(9000)).chars().count(), MAX_TEXT);
    }

    #[test]
    fn the_last_used_tmux_session() {
        let w = windows("5 $1 @1 1 0 %1 old\n9 $2 @2 0 1 %2 my long window name\n9 $2 @3 1 2 %4 vim\nbad line\n");
        assert_eq!(w, [("@2".into(), "1 my long ".into(), false, "%2".into()), ("@3".into(), "2 vim".into(), true, "%4".into())]);
        assert!(windows("").is_empty());
    }
}
