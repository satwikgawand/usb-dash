mod actions;
mod agents;
mod config;
mod device;
mod focus;
mod hook;
mod hub;
mod idle;
mod lights;
mod music;
mod preview;
mod procs;
mod stats;
mod system;
mod theme;
mod view;
mod workspaces;

use serde_json::json;
use std::{fs, io::Read, net::Ipv4Addr, os::unix::fs::DirBuilderExt, path::Path, process::ExitCode, sync::Arc};
use tokio::{net::TcpListener, signal::unix::{SignalKind, signal}, sync::{Notify, mpsc, watch}};

pub const PAGE: &str = include_str!("../page/dist/dash.html");

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("hook") {
        hook::run();
        return ExitCode::SUCCESS;
    }
    let dir = hook::runtime_dir();
    let done = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string()).and_then(|rt| rt.block_on(serve(&dir)));
    let _ = fs::remove_file(dir.join("url"));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => { eprintln!("error: {e}"); ExitCode::FAILURE }
    }
}

/// test/claude-live.sh runs a copy without an iPad and without the lock rule. Never in a release build.
pub fn testing() -> bool {
    cfg!(test) || (cfg!(debug_assertions) && std::env::var_os("USB_DASH_TEST").is_some())
}

pub fn new_secret() -> std::io::Result<String> {
    let mut b = [0u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// The parts that a tap can reach.
#[derive(Clone)]
struct Desk { hub: hub::Hub, agents: agents::Agents, music: mpsc::Sender<String>, focus: mpsc::Sender<String>, config: watch::Receiver<config::Config>, touch: idle::Touch, view: watch::Sender<view::View>, macro_ran: Arc<Notify> }

/// A device only sends an ID. An ID nobody knows does nothing.
async fn tap(id: String, desk: Desk) {
    desk.touch.now();
    let note = if id.starts_with("music.") {
        let _ = desk.music.try_send(id);
        return;
    } else if id.starts_with("focus.") {
        let _ = desk.focus.try_send(id);
        return;
    } else if let Some(screen) = id.strip_prefix("nav.") {
        desk.view.send_replace(match screen { "term" => view::View::Term, "system" => view::View::System, _ => view::View::Off });
        return;
    } else if let Some(agent) = id.strip_prefix("view:") {
        desk.view.send_replace(view::View::Agent(agent.into()));
        return;
    } else if let Some((yes, question)) = id.strip_prefix("ask.allow:").map(|q| (true, q)).or(id.strip_prefix("ask.deny:").map(|q| (false, q))) {
        if actions::locked().await { Err("The laptop is locked") }
        else if !desk.agents.answer(question, yes) { Err("Too late: use the laptop") }
        else { Ok(if yes { "Allowed" } else { "Denied" }.into()) }
    } else if let Some(a) = id.strip_prefix("agent:").and_then(|id| desk.agents.find(id)) {
        actions::focus(a.pid, a.pane).await.map(|()| format!("Opened {}", a.name))
    } else if id == "term.open" {
        view::open_term().await.map(|()| "Opened tmux".into())
    } else if let Some(n) = id.strip_prefix("term.win:") {
        view::select(&desk.hub, n).await.map(|()| String::new())
    } else if let Some(n) = id.strip_prefix("ws:") {
        workspaces::open(&desk.hub, n).await.map(|()| String::new())
    } else if let Some(name) = id.strip_prefix("macro:") {
        let found = desk.config.borrow().macros.iter().find(|m| m.id == name).cloned();
        let Some(m) = found else { return };
        let ran = actions::launch(&m.command).await;
        desk.macro_ran.notify_one();
        ran.map(|()| format!("Sent: {}", m.label))
    } else {
        return;
    };
    let note = note.unwrap_or_else(String::from);
    if !note.is_empty() { desk.hub.flash("note", json!(note.chars().take(26).collect::<String>())); }
}

/// An adapter may end, for example when its tools are missing. A crash in one restarts the service.
async fn crashed(mut devices: tokio::task::JoinSet<()>) -> tokio::task::JoinError {
    while let Some(end) = devices.join_next().await {
        if let Err(e) = end { return e; }
    }
    std::future::pending().await
}

async fn serve(dir: &Path) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let hub = hub::Hub::new();
    let settings = config::start(hub.clone());
    let config = settings.borrow().clone();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).await
        .map_err(|e| format!("cannot use port {}: {e}. Is the dash already running?", config.port))?;
    eprintln!("preview: http://127.0.0.1:{}", config.port);

    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(text)?;
    let secret = new_secret().map_err(text)?;
    let agents = agents::Agents::new(hub.clone(), dir, settings.clone());
    let (tx, mut taps) = mpsc::channel::<String>(32);
    let current = config::home("XDG_STATE_HOME", ".local/state").join("omarchy/current");
    tokio::spawn(theme::watch(hub.clone(), current));
    tokio::spawn(system::watch(hub.clone()));
    tokio::spawn(agents.clone().watch());
    let (music, music_taps) = mpsc::channel(16);
    tokio::spawn(music::watch(hub.clone(), music_taps));
    let (focus, focus_taps) = mpsc::channel(16);
    tokio::spawn(focus::watch(hub.clone(), focus_taps, dir.join("focus.json")));
    tokio::spawn(workspaces::watch(hub.clone()));
    let (view, wanted) = watch::channel(view::View::Off);
    tokio::spawn(stats::watch(hub.clone(), wanted.clone()));
    tokio::spawn(view::watch(hub.clone(), agents.clone(), wanted));
    let macro_ran = Arc::new(Notify::new());
    tokio::spawn(lights::watch(hub.clone(), settings.clone(), macro_ran.clone()));
    let touch = idle::Touch::new();
    tokio::spawn(idle::watch(hub.clone(), settings.clone(), touch.clone()));
    let (h, t, a, s) = (hub.clone(), tx.clone(), agents.clone(), secret.clone());
    let web = tokio::spawn(async move { preview::serve_http(listener, h, t, a, &s).await });
    let devices = device::start(&hub, &tx);
    agents::write_private(&dir.join("url"), format!("http://127.0.0.1:{}/status/{secret}\n", config.port).as_bytes()).map_err(text)?;

    let _picture = signal(SignalKind::user_defined1()).map_err(text)?; // see device/inspector.rs; unhandled it would end the program
    let mut term = signal(SignalKind::terminate()).map_err(text)?;
    let desk = Desk { hub, agents, music, focus, config: settings, touch, view, macro_ran };
    let taps = async {
        while let Some(id) = taps.recv().await { tokio::spawn(tap(id, desk.clone())); }
    };
    tokio::select! {
        _ = term.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
        r = web => Err(format!("web server stopped: {r:?}")),
        e = crashed(devices) => Err(format!("device adapter stopped: {e}")),
        _ = taps => Err("tap channel closed".to_string()),
    }
}
