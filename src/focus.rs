//! The focus timer. The laptop keeps the time, so it goes on without the iPad.
use crate::{actions, agents::write_private, hub::Hub, procs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::Duration};
use tokio::{sync::mpsc, time::{MissedTickBehavior, interval}};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Timer { Off, Run { total: u32, end: f64 }, Pause { total: u32, left: u32 } }

impl Timer {
    fn left(end: f64, now: f64) -> u32 { (end - now).ceil().max(0.0) as u32 }

    fn tap(self, id: &str, now: f64) -> Timer {
        match (id, self) {
            ("focus.start.25", _) => Timer::Run { total: 1500, end: now + 1500.0 },
            ("focus.start.5", _) => Timer::Run { total: 300, end: now + 300.0 },
            ("focus.pause", Timer::Run { total, end }) => Timer::Pause { total, left: Timer::left(end, now) },
            ("focus.resume", Timer::Pause { total, left }) => Timer::Run { total, end: now + left as f64 },
            ("focus.reset", _) => Timer::Off,
            _ => self,
        }
    }

    fn view(self, now: f64) -> Value {
        match self {
            Timer::Off => json!({"left": 1500, "total": 1500, "state": "off"}),
            Timer::Run { total, end } => json!({"left": Timer::left(end, now), "total": total, "state": "run"}),
            Timer::Pause { total, left } => json!({"left": left, "total": total, "state": "pause"}),
        }
    }
}

pub async fn watch(hub: Hub, mut taps: mpsc::Receiver<String>, file: PathBuf) {
    // Kept in a file, so a restart of the service does not lose a running timer.
    let mut timer: Timer = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Timer::Off);
    let mut every = interval(Duration::from_millis(250));
    every.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        let before = timer;
        tokio::select! {
            Some(id) = taps.recv() => timer = timer.tap(&id, procs::uptime()),
            _ = every.tick(), if matches!(timer, Timer::Run { .. }) || hub.get("focus").is_none() => {
                if let Timer::Run { total, end } = timer && procs::uptime() >= end {
                    timer = Timer::Off;
                    let (head, text) = if total == 300 { ("Break is over", "Ready for the next round?") } else { ("Focus time is over", "Take a 5 minute break.") };
                    hub.flash("note", json!(head));
                    tokio::spawn(actions::notify(head, text));
                }
            }
        }
        hub.set("focus", timer.view(procs::uptime()));
        if timer != before { let _ = write_private(&file, &serde_json::to_vec(&timer).unwrap()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_pause_resume_reset() {
        let t = Timer::Off.tap("focus.start.5", 100.0);
        assert_eq!(t.view(110.4), json!({"left": 290, "total": 300, "state": "run"}));
        let p = t.tap("focus.pause", 160.0);
        assert_eq!(p.view(9999.0), json!({"left": 240, "total": 300, "state": "pause"}));
        assert_eq!(p.tap("focus.resume", 1000.0).view(1040.0)["left"], 200);
        assert_eq!(p.tap("focus.reset", 0.0), Timer::Off);
        assert_eq!(Timer::Off.tap("focus.pause", 0.0), Timer::Off);
        assert_eq!(p.tap("focus.nonsense", 0.0), p);
        assert_eq!(t.view(5000.0)["left"], 0);
    }
}
