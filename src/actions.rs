//! Things a tap does on the laptop.
use crate::{agents::Pane, procs};
use serde_json::Value;
use std::{process::Stdio, time::Duration};
use tokio::{process::Command, time::{sleep, timeout}};

/// Runs a program directly, never through a shell.
pub async fn output(program: &str, args: &[&str]) -> Option<String> {
    let run = Command::new(program).args(args).kill_on_drop(true).output();
    let out = timeout(Duration::from_secs(3), run).await.ok()?.ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The window that shows one of these programs.
fn window_of(windows: &Value, pids: impl IntoIterator<Item = u32>) -> Option<String> {
    pids.into_iter().flat_map(procs::ancestors).find_map(|p| {
        let w = windows.as_array()?.iter().find(|w| w["pid"].as_u64() == Some(p.pid.into()))?;
        w["address"].as_str().filter(|a| a.starts_with("0x") && a[2..].chars().all(|c| c.is_ascii_hexdigit())).map(String::from)
    })
}

/// Asks Hyprland for something as JSON.
pub async fn ask(what: &[&str]) -> Option<Value> {
    serde_json::from_str(&output("hyprctl", &[what, &["-j"]].concat()).await?).ok()
}

pub async fn notify(head: &str, text: &str) {
    if output("omarchy-notification-send", &["--app-name", "USB dash", head, text]).await.is_none() {
        output("notify-send", &["-a", "USB dash", head, text]).await;
    }
}

/// No clear answer counts as locked.
pub async fn locked() -> bool {
    if crate::testing() { return false; }
    ask(&["locked"]).await.is_none_or(|v| v["locked"] != false)
}

/// Makes the desktop ready for a tap. A locked laptop stays locked and the tap does nothing.
pub async fn awake() -> Result<(), &'static str> {
    if locked().await { return Err("The laptop is locked"); }
    // Nothing can get the focus under Omarchy's screensaver. This is how Omarchy closes it
    // itself. The idle time goes on, so the laptop still locks when it should.
    if output("pkill", &["-f", "[/]usr/lib/omarchy-screensaver/omarchy-screensaver"]).await.is_some() {
        sleep(Duration::from_millis(400)).await;
    }
    Ok(())
}

/// Runs a command from the config file. It gets its own scope, so it goes on when the dash restarts.
pub async fn launch(command: &str) -> Result<(), &'static str> {
    awake().await?;
    let mut child = Command::new("systemd-run").args(["--user", "--scope", "--collect", "--quiet", "--", "sh", "-c", command])
        .current_dir(crate::config::home("HOME", "")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|_| "Cannot run it")?;
    // Most commands go on running. Only a missing program is worth a message.
    match timeout(Duration::from_millis(700), child.wait()).await {
        Ok(Ok(s)) if matches!(s.code(), Some(126 | 127)) => Err("Command not found"),
        Ok(_) => Ok(()),
        Err(_) => { tokio::spawn(async move { child.wait().await }); Ok(()) }
    }
}

/// Brings a window to the front, or says why not.
pub async fn focus(pid: Option<u32>, pane: Option<Pane>) -> Result<(), &'static str> {
    awake().await?;
    let windows = ask(&["clients"]).await.ok_or("No window found")?;
    let window = match &pane {
        // The multiplexer's server owns the agent, so look for the window of its client.
        Some(Pane::Tmux { socket, pane }) => {
            let t = |a: &'static [&'static str]| [&["-S", socket.as_str()], a, &["-t", pane.as_str()]].concat();
            output("tmux", &t(&["select-window"])).await;
            output("tmux", &t(&["select-pane"])).await;
            let clients = output("tmux", &t(&["list-clients", "-F", "#{client_pid}"])).await.unwrap_or_default();
            window_of(&windows, clients.lines().filter_map(|l| l.parse().ok()))
        }
        Some(Pane::Herdr { pane }) => {
            output("herdr", &["agent", "focus", pane]).await;
            window_of(&windows, procs::all().into_iter().filter(|p| p.name == "herdr").map(|p| p.pid))
        }
        None => None,
    };
    let address = window.or_else(|| window_of(&windows, pid)).ok_or("No window found")?;
    let lua = format!("hl.dsp.focus({{ window = \"address:{address}\" }})");
    // Hyprland answers "ok" even when the focus did not move, so look.
    for _ in 0..4 {
        output("hyprctl", &["dispatch", &lua]).await;
        sleep(Duration::from_millis(80)).await;
        if ask(&["activewindow"]).await.is_some_and(|w| w["address"] == address.as_str()) { return Ok(()); }
        sleep(Duration::from_millis(200)).await;
    }
    Err("The window did not open")
}
