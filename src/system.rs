//! Clock and laptop battery.
use crate::hub::Hub;
use serde_json::{Value, json};
use std::{fs, time::Duration};

fn battery() -> Value {
    let read = |p: std::path::PathBuf| fs::read_to_string(p).unwrap_or_default().trim().to_string();
    // "BAT*" only: the iPad and wireless mice also show up as batteries.
    fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("BAT"))
        .find_map(|e| read(e.path().join("capacity")).parse::<u8>().ok())
        .map_or(Value::Null, |n| json!(n.min(100)))
}

pub async fn watch(hub: Hub) {
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    for n in 0u64.. {
        every.tick().await;
        let now = chrono::Local::now();
        hub.set("clock", json!({"time": now.format("%H:%M").to_string(), "date": now.format("%A %-d %B").to_string()}));
        if n % 30 == 0 {
            hub.set("battery", battery());
        }
    }
}
