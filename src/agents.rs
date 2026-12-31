//! Agent sessions. Anything on this laptop can report one: see "Other agents" in README.md.
use crate::{actions, config::Config, hub::Hub, procs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::Ordering::Relaxed}, time::Duration};
use tokio::sync::{oneshot, watch};

const MAX_SESSIONS: usize = 32;
const WAIT: f64 = 20.0;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State { Ready, Working, Needs, Done, End }

/// Where the agent runs, when a terminal multiplexer sits between it and the window.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pane { Tmux { socket: String, pane: String }, Herdr { pane: String } }

/// One report. Only `id` and `state` are required.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub state: State,
    pub name: Option<String>,
    pub doing: Option<String>,
    /// Names one question. `working` with a key answers that question only, without a key all of them.
    pub key: Option<String>,
    /// The shell command a question is about.
    pub command: Option<String>,
    /// "new": only add an unknown session. "working": only change a session that is working.
    pub only: Option<String>,
    pub pid: Option<u32>,
    pub pane: Option<Pane>,
    /// A Claude Code transcript, for the read-only view.
    pub log: Option<String>,
}

/// A permission request that can be answered on the iPad.
#[derive(Deserialize)]
pub struct Question {
    pub report: Report,
    /// "wants to run a command", and in which folder.
    pub what: String,
    pub folder: String,
    /// Everything the answer is about. `whole` is false if some of it had to be left out.
    pub text: String,
    pub whole: bool,
}

struct Open { id: String, session: String, key: String, shown: Value, until: f64, answer: oneshot::Sender<bool> }

#[derive(Clone, Serialize, Deserialize)]
struct Need { key: String, doing: String, command: Option<String>, since: f64 }

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    id: String,
    name: String,
    state: State,
    doing: String,
    needs: Vec<Need>,
    changed: f64,
    pid: Option<u32>,
    started: f64,
    pane: Option<Pane>,
    #[serde(default)]
    log: Option<String>,
}

#[derive(Default)]
struct Store { list: Vec<Session>, open: Vec<Open> }

pub struct Found { pub name: String, pub pid: Option<u32>, pub pane: Option<Pane>, pub log: Option<String> }

fn short(s: &str, max: usize) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max { line } else { line.chars().take(max - 1).chain(['…']).collect() }
}

impl Store {
    fn apply(&mut self, r: Report, now: f64) {
        if r.id.is_empty() || r.id.len() > 100 { return; }
        let at = self.list.iter().position(|s| s.id == r.id);
        if r.state == State::End {
            if let Some(i) = at { self.list.remove(i); }
            return;
        }
        let i = at.unwrap_or_else(|| {
            if self.list.len() >= MAX_SESSIONS { self.list.remove(0); }
            self.list.push(Session { id: r.id.clone(), name: "agent".into(), state: State::Ready, doing: String::new(), needs: vec![], changed: now, pid: None, started: 0.0, pane: None, log: None });
            self.list.len() - 1
        });
        let s = &mut self.list[i];
        if let Some(n) = &r.name { s.name = short(n, 60); }
        if r.pane.is_some() { s.pane = r.pane; }
        if r.log.is_some() { s.log = r.log; }
        if let Some(p) = r.pid.and_then(procs::get) { (s.pid, s.started) = (Some(p.pid), p.started); }
        match r.only.as_deref() {
            Some("new") if at.is_some() => return,
            Some("working") if at.is_some() && (s.state != State::Working || !s.needs.is_empty()) => return,
            _ => {}
        }
        let doing = short(r.doing.as_deref().unwrap_or(""), 80);
        s.changed = now;
        if r.state == State::Needs {
            let key = r.key.unwrap_or_else(|| "*".into());
            // "*" is a general "it waits for something": a known question says more.
            if s.needs.iter().any(|n| n.key == key) || (key == "*" && !s.needs.is_empty()) { return; }
            s.needs.retain(|n| n.key != "*");
            s.needs.push(Need { key, doing, command: r.command, since: now });
            return;
        }
        match &r.key {
            Some(k) => s.needs.retain(|n| n.key != *k && n.key != "*"),
            None => s.needs.clear(),
        }
        s.state = r.state;
        s.doing = doing;
    }

    /// Clears questions whose command is running now, and sessions whose program is gone.
    fn check(&mut self, now: f64) {
        self.list.retain(|s| match s.pid {
            Some(pid) => procs::get(pid).is_some_and(|p| p.started == s.started),
            None => now - s.changed < 6.0 * 3600.0,
        });
        for s in &mut self.list {
            let Some(pid) = s.pid else { continue };
            let before = s.needs.len();
            s.needs.retain(|n| !n.command.as_ref().is_some_and(|c| procs::command_started(pid, c, n.since)));
            if s.needs.len() < before { (s.state, s.doing) = (State::Working, "Running the approved command".into()); }
        }
    }

    /// What the page shows. Sessions that need you come first, the longest wait on top.
    fn view(&self, now: f64) -> Value {
        let mut list: Vec<&Session> = self.list.iter().collect();
        list.sort_by(|a, b| { let k = |s: &Session| s.needs.first().map_or(f64::MAX, |n| n.since); k(a).total_cmp(&k(b)) });
        list.iter().map(|s| {
            let ago = ((now - s.changed) / 60.0) as u64;
            let (state, doing) = match (s.needs.first(), s.state) {
                (Some(n), _) => (State::Needs, n.doing.clone()),
                (_, State::Done) => (State::Done, match ago { 0 => "Finished just now".into(), 1..60 => format!("Finished {ago} min ago"), _ => format!("Finished {} h ago", ago / 60) }),
                (_, st) => (st, s.doing.clone()),
            };
            json!({"id": s.id, "name": s.name, "state": state, "doing": doing})
        }).collect()
    }
}

#[derive(Clone)]
pub struct Agents { store: Arc<Mutex<Store>>, hub: Hub, file: PathBuf, config: watch::Receiver<Config> }

impl Agents {
    /// `dir` is private to the user and is emptied by a reboot.
    pub fn new(hub: Hub, dir: &Path, config: watch::Receiver<Config>) -> Self {
        let file = dir.join("sessions.json");
        let list = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let a = Agents { store: Arc::new(Mutex::new(Store { list, open: vec![] })), hub, file, config };
        a.change(|s, now| s.check(now));
        a
    }

    fn change(&self, f: impl FnOnce(&mut Store, f64)) {
        let mut store = self.store.lock().unwrap();
        let now = procs::uptime();
        f(&mut store, now);
        // Answered in the terminal, stopped or ended: then the iPad has nothing to answer.
        let Store { list, open } = &mut *store;
        open.retain(|o| list.iter().any(|s| s.id == o.session && s.needs.iter().any(|n| n.key == o.key)));
        self.hub.set("agents", store.view(now));
        let first = store.open.first();
        if self.hub.get("ask").is_none_or(|a| a["id"].as_str() != first.map(|o| o.id.as_str())) {
            self.hub.set("ask", first.map_or(Value::Null, |o| { let mut v = o.shown.clone(); v["left"] = ((o.until - now).ceil().max(1.0) as u64).into(); v }));
        }
    }

    pub fn report(&self, r: Report) {
        self.change(|s, now| s.apply(r, now));
        // So a waiting agent is still there after the service restarts.
        let list = serde_json::to_vec(&self.store.lock().unwrap().list).unwrap();
        let _ = write_private(&self.file, &list);
    }

    pub fn find(&self, id: &str) -> Option<Found> {
        self.store.lock().unwrap().list.iter().find(|s| s.id == id).map(|s| Found { name: s.name.clone(), pid: s.pid, pane: s.pane.clone(), log: s.log.clone() })
    }

    /// Shows the question on the iPad and waits for a tap, 20 seconds at most. The normal
    /// question in the terminal works all the time, and the first answer counts.
    pub async fn ask(&self, q: Question) -> Option<bool> {
        let (session, key) = (q.report.id.clone(), q.report.key.clone()?);
        self.report(q.report);
        if !self.config.borrow().approve || self.hub.approvers.load(Relaxed) == 0 || actions::locked().await { return None; }
        let id = crate::new_secret().ok()?;
        let name = self.find(&session)?.name;
        let shown = json!({"id": id, "agent": session, "name": name, "what": q.what, "folder": q.folder, "text": q.text, "whole": q.whole});
        let (answer, wait) = oneshot::channel();
        let _gone = Gone(self, id.clone());
        self.change(|s, now| s.open.push(Open { id, session, key, shown, until: now + WAIT, answer }));
        tokio::time::timeout(Duration::from_secs_f64(WAIT), wait).await.ok()?.ok()
    }

    /// False if the question is no longer open.
    pub fn answer(&self, id: &str, yes: bool) -> bool {
        let mut sent = false;
        self.change(|s, now| {
            let Some(i) = s.open.iter().position(|o| o.id == id) else { return };
            // No Allow for something that was not shown in full, whatever the page says.
            if yes && s.open[i].shown["whole"] != true { return; }
            let o = s.open.remove(i);
            sent = o.answer.send(yes).is_ok();
            if let Some(a) = s.list.iter_mut().find(|a| sent && a.id == o.session) {
                a.needs.retain(|n| n.key != o.key);
                (a.state, a.doing, a.changed) = (State::Working, if yes { "Allowed on the dash" } else { "Denied on the dash" }.into(), now);
            }
        });
        sent
    }

    pub async fn watch(self) {
        let mut every = tokio::time::interval(Duration::from_secs(1));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            every.tick().await;
            self.change(|s, now| s.check(now));
        }
    }
}

/// Takes the question off the iPad when the wait ends, also if Claude Code went away.
struct Gone<'a>(&'a Agents, String);
impl Drop for Gone<'_> {
    fn drop(&mut self) { self.0.change(|s, _| s.open.retain(|o| o.id != self.1)); }
}

pub fn write_private(file: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = file.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?.write_all(data)?;
    fs::rename(tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(s: &mut Store, now: f64, v: Value) { s.apply(serde_json::from_value(v).unwrap(), now); }
    fn states(s: &Store, now: f64) -> Vec<String> {
        s.view(now).as_array().unwrap().iter().map(|a| format!("{} {} {}", a["id"].as_str().unwrap(), a["state"].as_str().unwrap(), a["doing"].as_str().unwrap())).collect()
    }

    #[test]
    fn a_question_stays_until_it_is_answered() {
        let mut s = Store::default();
        send(&mut s, 1.0, json!({"id": "a", "state": "working"}));
        send(&mut s, 2.0, json!({"id": "a", "state": "needs", "key": "k1", "doing": "one"}));
        send(&mut s, 3.0, json!({"id": "a", "state": "needs", "key": "k2", "doing": "two"}));
        send(&mut s, 4.0, json!({"id": "a", "state": "working", "key": "other", "doing": "x"}));
        assert_eq!(states(&s, 4.0), ["a needs one"]);
        send(&mut s, 5.0, json!({"id": "a", "state": "working", "key": "k1", "doing": "x"}));
        assert_eq!(states(&s, 5.0), ["a needs two"]);
        send(&mut s, 6.0, json!({"id": "a", "state": "done"}));
        assert_eq!(states(&s, 200.0), ["a done Finished 3 min ago"]);
    }

    #[test]
    fn late_and_repeated_events_do_not_change_the_state() {
        let mut s = Store::default();
        send(&mut s, 1.0, json!({"id": "a", "state": "needs", "doing": "error"}));
        send(&mut s, 2.0, json!({"id": "a", "state": "done", "only": "working"}));
        send(&mut s, 3.0, json!({"id": "a", "state": "ready", "only": "new"}));
        assert_eq!(states(&s, 3.0), ["a needs error"]);
        send(&mut s, 4.0, json!({"id": "a", "state": "needs", "key": "k", "doing": "real"}));
        send(&mut s, 5.0, json!({"id": "a", "state": "needs", "doing": "general"}));
        assert_eq!(states(&s, 5.0), ["a needs real"]);
    }

    #[test]
    fn waiting_sessions_come_first_and_ended_ones_go() {
        let mut s = Store::default();
        for id in ["a", "b", "c"] { send(&mut s, 1.0, json!({"id": id, "state": "ready"})); }
        send(&mut s, 3.0, json!({"id": "c", "state": "needs"}));
        send(&mut s, 4.0, json!({"id": "b", "state": "needs"}));
        assert_eq!(states(&s, 4.0), ["c needs ", "b needs ", "a ready "]);
        send(&mut s, 5.0, json!({"id": "c", "state": "end"}));
        assert_eq!(states(&s, 5.0), ["b needs ", "a ready "]);
        for i in 0..100 { send(&mut s, 6.0, json!({"id": format!("x{i}"), "state": "ready"})); }
        assert_eq!(s.list.len(), MAX_SESSIONS);
    }

    fn question(id: &str, key: &str, whole: bool) -> Question {
        Question { report: serde_json::from_value(json!({"id": id, "state": "needs", "key": key, "name": id})).unwrap(), what: "w".into(), folder: "/".into(), text: "rm x".into(), whole }
    }

    #[tokio::test]
    async fn an_answer_counts_once_and_only_for_its_question() {
        let hub = Hub::new();
        let dir = std::env::temp_dir().join(format!("dash-ask-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let a = Agents::new(hub.clone(), &dir, watch::channel(crate::config::parse("").unwrap()).1);
        // Not connected: no waiting at all.
        assert_eq!(a.ask(question("s", "k0", true)).await, None);
        hub.approvers.store(1, Relaxed);
        let open = |q| { let a = a.clone(); tokio::spawn(async move { a.ask(q).await }) };
        let shown = || async { for _ in 0..200 { if let Some(i) = hub.get("ask").and_then(|v| v["id"].as_str().map(String::from)) { return i; } tokio::time::sleep(Duration::from_millis(10)).await; } panic!("not shown") };

        let (one, id) = (open(question("s", "k1", true)), shown().await);
        let two = open(question("t", "k2", false));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(!a.answer("wrong", true) && a.answer(&id, true) && !a.answer(&id, true));
        assert_eq!(one.await.unwrap(), Some(true));

        // The second one was not shown in full: Deny works, Allow does not.
        let id = shown().await;
        assert!(!a.answer(&id, true) && a.answer(&id, false));
        assert_eq!(two.await.unwrap(), Some(false));

        // Answered in the terminal.
        let (three, id) = (open(question("s", "k3", true)), shown().await);
        a.report(serde_json::from_value(json!({"id": "s", "state": "working", "key": "k3"})).unwrap());
        assert_eq!(three.await.unwrap(), None);
        assert!(!a.answer(&id, true));

        // Claude Code went away.
        let (four, _) = (open(question("s", "k4", true)), shown().await);
        four.abort();
        let _ = four.await;
        assert_eq!(hub.get("ask"), Some(Value::Null));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_started_command_and_a_dead_program_are_noticed() {
        let mut s = Store::default();
        let now = procs::uptime() - 0.02;
        let mut child = std::process::Command::new("sleep").arg("7.4321").spawn().unwrap();
        send(&mut s, now, json!({"id": "me", "state": "needs", "command": "sleep '7.4321'", "pid": std::process::id()}));
        send(&mut s, now, json!({"id": "other", "state": "needs", "command": "sleep 9.8765", "pid": std::process::id()}));
        send(&mut s, now, json!({"id": "gone", "state": "ready", "pid": child.id()}));
        std::thread::sleep(Duration::from_millis(100));
        s.check(now);
        assert_eq!(states(&s, now), ["other needs ", "me working Running the approved command", "gone ready "]);
        child.kill().unwrap();
        child.wait().unwrap();
        s.check(now);
        assert_eq!(s.list.len(), 2);
    }
}
