//! iPads over USB, through ios_webkit_debug_proxy (Safari Web Inspector). docs/ios9.md has the details.
use super::{Port, Profile, inspector::{self, Dialect, Target, dash_pages, get_json}};
use std::{env, fs, path::{Path, PathBuf}, process::Stdio, time::Duration};
use tokio::{process::{Child, Command}, time::{Instant, sleep}};

/// Not the proxy's usual 9221 and 9222: Chromium debugging uses 9222 too.
const LIST_PORT: u16 = 47331;

/// Taps come through the cable from Safari on the iPad, so it may answer permission questions.
pub static PROFILE: Profile = Profile { name: "iPad", approve: true };

fn proxy_path() -> Option<PathBuf> {
    let name = "ios_webkit_debug_proxy";
    let beside = env::current_exe().ok().and_then(|p| Some(p.parent()?.join(name)));
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/bin").join(name);
    env::var_os("USB_DASH_PROXY").map(PathBuf::from).into_iter().chain(beside).chain([dev]).find(|p| p.is_file())
}

/// Attached iPhones and iPads. The device number changes on every reconnect.
fn devices() -> Vec<String> {
    let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default().trim().to_string();
    let mut out: Vec<String> = fs::read_dir("/sys/bus/usb/devices").into_iter().flatten().flatten()
        .map(|e| e.path())
        .filter(|p| read(p.join("idVendor")) == "05ac" && read(p.join("idProduct")).starts_with("12"))
        .map(|p| format!("{} {}", p.display(), read(p.join("devnum"))))
        .collect();
    out.sort();
    out
}

fn start_proxy(path: &Path) -> std::io::Result<Child> {
    let ports = format!("null:{LIST_PORT},:{}-{}", LIST_PORT + 1, LIST_PORT + 8);
    Command::new(path).args(["-c", &ports]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).spawn()
}

pub async fn run(port: Port) {
    let Some(proxy) = proxy_path() else { return port.log("off, because ios_webkit_debug_proxy is not there: run install/install.sh") };
    loop {
        let here = devices();
        if here.is_empty() {
            port.log("not connected");
            sleep(Duration::from_secs(1)).await;
            continue;
        }
        // usbmuxd exits on unplug and the proxy never reconnects to it, so each
        // connection gets a new proxy. It also restarts if it stops being useful.
        match start_proxy(&proxy) {
            Ok(mut child) => {
                attached(&here, &mut child, &port).await;
                let _ = child.kill().await;
            }
            Err(e) => port.log(&format!("cannot start the proxy: {e}")),
        }
        sleep(Duration::from_secs(1)).await;
    }
}

async fn attached(here: &[String], proxy: &mut Child, port: &Port) {
    let (mut answered, mut useful) = (Instant::now(), Instant::now());
    while devices() == here && matches!(proxy.try_wait(), Ok(None)) {
        match pages().await {
            Ok(pages) => {
                answered = Instant::now();
                // After a proxy stops, iOS needs about 10 s before it lists the page to a new one.
                if pages.is_empty() && useful.elapsed() > Duration::from_secs(13) {
                    port.log("connected, but the Dash page is not open");
                }
                for url in pages {
                    let must = Some(("!!navigator.standalone", "the Dash page is open in Safari: open it from the Home Screen icon"));
                    let (worked, why) = inspector::run(port, Target { url: &url, dialect: Dialect::WebKit, must, here: &|| devices() == here }).await;
                    if worked {
                        (answered, useful) = (Instant::now(), Instant::now());
                    }
                    port.log(&format!("link lost: {why}"));
                }
            }
            Err(_) if answered.elapsed() > Duration::from_secs(10) => return,
            Err(_) => {}
        }
        if useful.elapsed() > Duration::from_secs(60) {
            return;
        }
        sleep(Duration::from_millis(500)).await;
    }
}

/// The proxy lists the devices on one port, and the pages of each device on another.
async fn pages() -> Result<Vec<String>, String> {
    let mut out = vec![];
    for device in get_json(LIST_PORT).await?.as_array().into_iter().flatten() {
        let Some(port) = device["url"].as_str().and_then(|u| u.rsplit(':').next()?.parse().ok()) else { continue };
        out.extend(dash_pages(&get_json(port).await?));
    }
    Ok(out)
}
