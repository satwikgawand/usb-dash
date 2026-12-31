//! The screens that show the dash, one file per kind of device. AGENTS.md explains how to add one.
//! An adapter finds its device and carries text. What a device may do is decided here, not there.
#[cfg(debug_assertions)]
mod chromium;
mod inspector;
mod ipad;

use crate::hub::{Fields, Hub, TapFilter};
use std::{sync::{Arc, Mutex, atomic::Ordering::Relaxed}};
use tokio::{sync::{broadcast::{self, error::RecvError}, mpsc}, task::JoinSet};

/// Starts every adapter. Each one waits by itself until its device is there. Add yours here.
pub fn start(hub: &Hub, taps: &mpsc::Sender<String>) -> JoinSet<()> {
    let mut all = JoinSet::new();
    let port = |profile| Port::new(hub.clone(), taps.clone(), profile);
    if !crate::testing() {
        all.spawn(ipad::run(port(&ipad::PROFILE)));
    }
    #[cfg(debug_assertions)]
    if let Some(debug) = chromium::debug_port() {
        all.spawn(chromium::run(port(&chromium::PROFILE), debug));
    }
    all
}

pub struct Profile {
    /// For the log.
    pub name: &'static str,
    /// May this device answer permission questions of agents? Only if no other program on the
    /// laptop can press its buttons. If unsure: false.
    pub approve: bool,
}

/// What an adapter gets: the way into the dash for one kind of device.
#[derive(Clone)]
pub struct Port { hub: Hub, taps: mpsc::Sender<String>, profile: &'static Profile, said: Arc<Mutex<String>> }

impl Port {
    pub fn new(hub: Hub, taps: mpsc::Sender<String>, profile: &'static Profile) -> Self {
        Port { hub, taps, profile, said: Arc::default() }
    }

    /// Writes to the log, but not the same thing twice in a row.
    pub fn log(&self, text: &str) {
        let mut said = self.said.lock().unwrap();
        if *said != text {
            eprintln!("{}: {text}", self.profile.name);
            *said = text.into();
        }
    }

    /// The page is there. `run` and `seq` are its Dash.run and Dash.seq(). Drop the session when the link breaks.
    pub fn open(&self, run: &str, seq: u64) -> Session {
        let (first, changes) = self.hub.subscribe();
        if self.profile.approve { self.hub.approvers.fetch_add(1, Relaxed); }
        Session { port: self.clone(), first: Some(first), changes, filter: TapFilter { run: run.into(), seq } }
    }
}

/// One connected page.
pub struct Session { port: Port, first: Option<Fields>, changes: broadcast::Receiver<Arc<Fields>>, filter: TapFilter }

impl Session {
    /// What to give to Dash.update: first everything, then each change. None when the dash stops.
    /// Safe to use in tokio::select!.
    pub async fn update(&mut self) -> Option<Fields> {
        loop {
            let mut fields = match self.first.take() {
                Some(f) => f,
                None => match self.changes.recv().await {
                    Ok(f) => Arc::unwrap_or_clone(f),
                    Err(RecvError::Lagged(_)) => {
                        let (all, changes) = self.port.hub.subscribe();
                        self.changes = changes;
                        all
                    }
                    Err(RecvError::Closed) => return None,
                },
            };
            if !self.port.profile.approve { fields.remove("ask"); }
            if !fields.is_empty() { return Some(fields); }
        }
    }

    /// Give every console message of the page to this. False if it was not a new tap.
    pub async fn tap(&mut self, console_text: &str) -> bool {
        let Some(id) = self.filter.accept(console_text) else { return false };
        if self.port.profile.approve || !id.starts_with("ask.") { let _ = self.port.taps.send(id).await; }
        true
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.port.profile.approve { self.port.hub.approvers.fetch_sub(1, Relaxed); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn try_out(profile: &'static Profile) -> (Vec<String>, Vec<String>, usize, usize) {
        let hub = Hub::new();
        let (tx, mut rx) = mpsc::channel(8);
        hub.set("ask", json!({"id": "q"}));
        hub.set("battery", json!(5));
        let mut s = Port::new(hub.clone(), tx, profile).open("r", 3);
        let mut seen: Vec<String> = s.update().await.unwrap().keys().cloned().collect();
        hub.set("ask", json!(null));
        hub.set("battery", json!(6));
        seen.extend(s.update().await.unwrap().keys().cloned());
        for (n, id) in [(3, "old"), (4, "ask.allow:q"), (5, "macro:x"), (5, "again")] {
            s.tap(&format!(r#"DASH:{{"id":"{id}","n":{n},"s":"r"}}"#)).await;
        }
        assert!(!s.tap("something else").await);
        let during = hub.approvers.load(Relaxed);
        drop(s);
        let mut got = vec![];
        while let Ok(id) = rx.try_recv() { got.push(id); }
        (seen, got, during, hub.approvers.load(Relaxed))
    }

    #[tokio::test]
    async fn only_a_trusted_device_sees_and_answers_questions() {
        static YES: Profile = Profile { name: "yes", approve: true };
        static NO: Profile = Profile { name: "no", approve: false };
        let text = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(try_out(&YES).await, (text(&["ask", "battery", "ask"]), text(&["ask.allow:q", "macro:x"]), 1, 0));
        assert_eq!(try_out(&NO).await, (text(&["battery", "battery"]), text(&["macro:x"]), 0, 0));
    }
}
