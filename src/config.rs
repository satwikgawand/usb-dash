//! ~/.config/usb-dash/config.toml. Every value is optional; install/config.toml has the defaults.
use crate::{actions, hub::Hub};
use serde::Deserialize;
use serde_json::json;
use std::{env, fs, path::PathBuf, time::Duration};
use tokio::sync::watch;

const DEFAULTS: &str = include_str!("../install/config.toml");

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Macro { pub id: String, pub label: String, #[serde(default)] pub icon: String, pub command: String, /** Succeeds while the thing is on. */ #[serde(default)] pub on: String }

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    dock: Option<String>,
    port: Option<u16>,
    idle_minutes: Option<u32>,
    photos: Option<String>,
    approve: Option<bool>,
    #[serde(rename = "macro")]
    macros: Option<Vec<Macro>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config { pub dock: String, pub port: u16, pub idle_minutes: u32, pub photos: Option<PathBuf>, pub approve: bool, pub macros: Vec<Macro> }

pub fn home(var: &str, default: &str) -> PathBuf {
    env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").expect("HOME is not set")).join(default))
}

pub fn parse(text: &str) -> Result<Config, String> {
    let read = |t: &str| toml::from_str::<File>(t).map_err(|e| e.to_string());
    let (f, d) = (read(text)?, read(DEFAULTS)?);
    let dock = f.dock.or(d.dock).unwrap();
    if !["left", "right"].contains(&dock.as_str()) { return Err("dock must be \"left\" or \"right\"".into()); }
    let port = f.port.or(d.port).unwrap();
    if !(1024..=65000).contains(&port) { return Err("port must be from 1024 to 65000".into()); }
    let macros = f.macros.or(d.macros).unwrap();
    if macros.len() > 24 { return Err("there is room for 24 macros".into()); }
    for (i, m) in macros.iter().enumerate() {
        if m.id.is_empty() || m.id.len() > 40 || !m.id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
            return Err(format!("macro id {:?}: use letters, numbers, - and _", m.id));
        }
        if macros[..i].iter().any(|o| o.id == m.id) { return Err(format!("macro id {:?} is there twice", m.id)); }
        if m.command.trim().is_empty() { return Err(format!("macro {:?} has no command", m.id)); }
    }
    let photos = f.photos.filter(|p| !p.is_empty()).map(|p| match p.strip_prefix("~/") { Some(r) => home("HOME", "").join(r), None => p.into() });
    Ok(Config { dock, port, idle_minutes: f.idle_minutes.or(d.idle_minutes).unwrap(), photos, approve: f.approve.or(d.approve).unwrap(), macros })
}

fn read() -> Result<Config, String> {
    match fs::read_to_string(home("XDG_CONFIG_HOME", ".config").join("usb-dash/config.toml")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => parse(""),
        Err(e) => Err(e.to_string()),
        Ok(t) => parse(&t),
    }
}

async fn complain(e: String) {
    eprintln!("config: {e}");
    actions::notify("Mistake in the USB dash config", &e.lines().next().unwrap_or("").chars().take(200).collect::<String>()).await;
}

fn show(hub: &Hub, c: &Config) {
    hub.set("dock", json!(c.dock));
    hub.set("macros", c.macros.iter().map(|m| json!({"id": m.id, "label": m.label, "icon": m.icon})).collect());
}

/// The config now. Later changes to the file come through the receiver. A file with a
/// mistake never stops the dash: the last good values stay.
pub fn start(hub: Hub) -> watch::Receiver<Config> {
    let mut last = read();
    let first = last.clone().unwrap_or_else(|e| { tokio::spawn(complain(e)); parse("").expect("the defaults are valid") });
    show(&hub, &first);
    let (tx, rx) = watch::channel(first);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let now = read();
            if now == last { continue; }
            last = now.clone();
            match now {
                Ok(c) => { show(&hub, &c); tx.send_replace(c); }
                Err(e) => complain(e).await,
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_changes() {
        let c = parse("").unwrap();
        assert_eq!((c.dock.as_str(), c.port, c.idle_minutes, c.macros.len(), c.photos), ("left", 47321, 5, 18, None));
        let c = parse("dock = 'right'\nphotos = '~/a b'\nmacro = []").unwrap();
        assert_eq!((c.dock.as_str(), c.macros.len()), ("right", 0));
        assert!(c.photos.unwrap().ends_with("a b"));
        assert_eq!(parse("[[macro]]\nid='x'\nlabel='X'\ncommand='true'").unwrap().macros.len(), 1);
    }

    #[test]
    fn mistakes_are_refused() {
        let m = |id: &str, cmd: &str| format!("[[macro]]\nid='{id}'\nlabel='X'\ncommand='{cmd}'\n");
        for bad in ["dock = 'top'".into(), "port = 80".into(), "port = 'x'".into(), "dcok = 'left'".into(), "dock =".into(), m("a b", "x"), m("", "x"), m("a", " "), m("a", "x").repeat(2), (0..25).map(|i| m(&format!("m{i}"), "x")).collect::<String>()] {
            assert!(parse(&bad).is_err(), "{bad}");
        }
    }
}
