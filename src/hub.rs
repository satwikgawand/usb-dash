//! The current state of the dash. Every display (iPad, preview) gets it from here.
//! A display needs only two things: `Hub::subscribe` and a channel for tap IDs.
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex, atomic::AtomicBool};
use tokio::sync::broadcast;

pub type Fields = Map<String, Value>;

#[derive(Clone)]
pub struct Hub {
    state: Arc<Mutex<Fields>>,
    tx: broadcast::Sender<Arc<Fields>>,
    /// Is the dash on the iPad running?
    pub ipad: Arc<AtomicBool>,
}

impl Hub {
    pub fn new() -> Self {
        Hub { state: Arc::default(), tx: broadcast::channel(64).0, ipad: Arc::default() }
    }

    /// Stores one field and sends it, but only if it changed.
    pub fn set(&self, key: &str, value: Value) {
        let mut state = self.state.lock().unwrap();
        if state.get(key) == Some(&value) {
            return;
        }
        state.insert(key.into(), value.clone());
        let _ = self.tx.send(Arc::new(Map::from_iter([(key.to_string(), value)])));
    }

    /// Does any display listen?
    pub fn watched(&self) -> bool {
        self.tx.receiver_count() > 0
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.state.lock().unwrap().get(key).cloned()
    }

    /// Sends one field without storing it, for short messages.
    pub fn flash(&self, key: &str, value: Value) {
        let _ = self.tx.send(Arc::new(Map::from_iter([(key.to_string(), value)])));
    }

    /// Everything so far, plus all later changes. Nothing is lost between the two.
    pub fn subscribe(&self) -> (Fields, broadcast::Receiver<Arc<Fields>>) {
        let state = self.state.lock().unwrap();
        (state.clone(), self.tx.subscribe())
    }
}

/// Lets each real tap through once. Safari repeats old console messages after a reconnect.
pub struct TapFilter {
    pub run: String,
    pub seq: u64,
}

impl TapFilter {
    pub fn accept(&mut self, console_text: &str) -> Option<String> {
        let tap: Value = serde_json::from_str(console_text.strip_prefix("DASH:")?).ok()?;
        let (id, n) = (tap["id"].as_str()?, tap["n"].as_u64()?);
        if tap["s"].as_str()? != self.run || n <= self.seq || id.len() > 200 {
            return None;
        }
        self.seq = n;
        Some(id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sends_only_changes_and_starts_with_everything() {
        let hub = Hub::new();
        hub.set("a", json!(1));
        let (full, mut rx) = hub.subscribe();
        assert_eq!(Value::Object(full), json!({"a": 1}));
        hub.set("a", json!(1));
        hub.set("b", json!([2]));
        assert_eq!(Value::Object((*rx.try_recv().unwrap()).clone()), json!({"b": [2]}));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn old_and_foreign_taps_are_ignored() {
        let mut f = TapFilter { run: "r2".into(), seq: 3 };
        for old in [r#"DASH:{"id":"x","n":3,"s":"r2"}"#, r#"DASH:{"id":"x","n":9,"s":"r1"}"#, r#"DASH:{"id":"x","n":9}"#, "DASH:nope", "hello", r#"DASH:{"id":5,"n":9,"s":"r2"}"#] {
            assert_eq!(f.accept(old), None, "{old}");
        }
        let tap = r#"DASH:{"id":"music.next","n":4,"s":"r2"}"#;
        assert_eq!(f.accept(tap).as_deref(), Some("music.next"));
        assert_eq!(f.accept(tap), None);
    }
}
