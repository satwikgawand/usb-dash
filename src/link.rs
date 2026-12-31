//! The iPad over USB, through ios_webkit_debug_proxy (Safari Web Inspector).
use crate::{PAGE, hub::{Fields, Hub, TapFilter}};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::atomic::Ordering::Relaxed;
use std::{collections::VecDeque, env, fs, hash::{DefaultHasher, Hash, Hasher}, path::{Path, PathBuf}, process::Stdio, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, process::{Child, Command}, signal::unix::{SignalKind, signal}, sync::{broadcast::error::RecvError, mpsc}, time::{Instant, sleep, timeout}};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

/// Not the proxy's usual 9221 and 9222: Chromium debugging uses 9222 too.
const LIST_PORT: u16 = 47331;
const BEAT: Duration = Duration::from_secs(2);
const SILENCE: Duration = Duration::from_secs(6);

pub fn proxy_path() -> Option<PathBuf> {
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

pub async fn run(hub: Hub, taps: mpsc::Sender<String>, proxy: PathBuf) {
    let mut said = String::new();
    let mut say = move |s: String| if s != said { eprintln!("iPad: {s}"); said = s; };
    loop {
        let here = devices();
        if here.is_empty() {
            say("not connected".into());
            sleep(Duration::from_secs(1)).await;
            continue;
        }
        // usbmuxd exits on unplug and the proxy never reconnects to it, so each
        // connection gets a new proxy. It also restarts if it stops being useful.
        match start_proxy(&proxy) {
            Ok(mut child) => {
                attached(&here, &mut child, &hub, &taps, &mut say).await;
                let _ = child.kill().await;
            }
            Err(e) => say(format!("cannot start the proxy: {e}")),
        }
        sleep(Duration::from_secs(1)).await;
    }
}

async fn attached(here: &[String], proxy: &mut Child, hub: &Hub, taps: &mpsc::Sender<String>, say: &mut impl FnMut(String)) {
    let (mut answered, mut useful) = (Instant::now(), Instant::now());
    while devices() == here && matches!(proxy.try_wait(), Ok(None)) {
        match dash_pages().await {
            Ok(pages) => {
                answered = Instant::now();
                // After a proxy stops, iOS needs about 10 s before it lists the page to a new one.
                if pages.is_empty() && useful.elapsed() > Duration::from_secs(13) {
                    say("connected, but the Dash page is not open".into());
                }
                for url in pages {
                    let (worked, why) = session(&url, here, hub, taps, say).await;
                    if worked {
                        (answered, useful) = (Instant::now(), Instant::now());
                    }
                    say(format!("link lost: {why}"));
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

async fn get_json(port: u16) -> Result<Value, String> {
    let get = async {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
        s.write_all(format!("GET /json HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        let mut buf = Vec::new();
        let mut part = [0u8; 8192];
        loop {
            if let Some(body) = http_body(&buf) {
                return Ok(body);
            }
            let n = s.read(&mut part).await?;
            if n == 0 || buf.len() > 1 << 20 {
                return Err(std::io::Error::other("bad answer"));
            }
            buf.extend_from_slice(&part[..n]);
        }
    };
    let body = timeout(Duration::from_secs(2), get).await.map_err(|_| "no answer")?.map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

/// The body, once all of it is here.
fn http_body(buf: &[u8]) -> Option<Vec<u8>> {
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&buf[..split]).ok()?;
    let len: usize = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length"))?.1.trim().parse().ok()?;
    buf.get(split + 4..(split + 4).checked_add(len)?).map(<[u8]>::to_vec)
}

/// Only the page made by tools/make-icon.mjs, never a normal website. The title
/// is no use for this: iOS keeps listing an old one.
fn is_dash(url: &str) -> bool {
    url.starts_with("data:text/html") && url.contains("%3Ctitle%3EDash%3C%2Ftitle%3E")
}

async fn dash_pages() -> Result<Vec<String>, String> {
    let mut out = vec![];
    for device in get_json(LIST_PORT).await?.as_array().into_iter().flatten() {
        let Some(port) = device["url"].as_str().and_then(|u| u.rsplit(':').next()?.parse().ok()) else { continue };
        for page in get_json(port).await?.as_array().into_iter().flatten() {
            let is = |k: &str| page[k].as_str().unwrap_or("");
            if is_dash(is("url")) && !is("webSocketDebuggerUrl").is_empty() {
                out.push(is("webSocketDebuggerUrl").to_string());
            }
        }
    }
    Ok(out)
}

struct Inspector {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    id: u64,
    events: VecDeque<Value>,
}

impl Inspector {
    async fn send(&mut self, method: &str, params: Value) -> Result<u64, String> {
        self.id += 1;
        let text = json!({"id": self.id, "method": method, "params": params}).to_string();
        timeout(SILENCE, self.ws.send(Message::Text(text.into()))).await.map_err(|_| "the iPad does not answer")?.map_err(|e| e.to_string())?;
        Ok(self.id)
    }

    async fn start_eval(&mut self, js: &str) -> Result<u64, String> {
        self.send("Runtime.evaluate", json!({"expression": js, "returnByValue": true})).await
    }

    async fn next(&mut self) -> Result<Value, String> {
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).map_err(|e| e.to_string()),
                Some(Ok(Message::Close(_))) | None => return Err("closed".into()),
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e.to_string()),
            }
        }
    }

    async fn answer(&mut self, id: u64, wait: Duration) -> Result<Value, String> {
        let get = async {
            loop {
                let m = self.next().await?;
                if m["id"] == id { return Ok(m); }
                if m["method"].is_string() { self.events.push_back(m); }
            }
        };
        timeout(wait, get).await.map_err(|_| "the iPad does not answer".to_string())?
    }

    async fn eval(&mut self, js: &str, wait: Duration) -> Result<Value, String> {
        let id = self.start_eval(js).await?;
        value(&self.answer(id, wait).await?)
    }
}

fn value(m: &Value) -> Result<Value, String> {
    if m["error"].is_object() || m["result"]["wasThrown"] == true {
        return Err(format!("page error: {}", if m["error"].is_object() { &m["error"] } else { &m["result"]["result"]["description"] }));
    }
    Ok(m["result"]["result"]["value"].clone())
}

/// JSON as a JavaScript expression. Old Safari does not allow these two characters in strings.
fn js(v: &impl serde::Serialize) -> String {
    serde_json::to_string(v).unwrap().replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn update(fields: &Fields) -> String {
    format!("Dash.update({});1", js(fields))
}

fn build() -> String {
    let mut h = DefaultHasher::new();
    PAGE.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// For tools/shot.sh: it asks for a picture with SIGUSR1 and decodes this file.
fn save_picture(data_url: &str) {
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        let _ = fs::write(Path::new(&dir).join("usb-dash-shot.b64"), data_url.split(',').nth(1).unwrap_or(""));
    }
}

/// Runs until the link breaks. Returns whether it ever worked, and why it ended.
async fn session(url: &str, here: &[String], hub: &Hub, taps: &mpsc::Sender<String>, say: &mut impl FnMut(String)) -> (bool, String) {
    let mut worked = false;
    let why = talk(url, here, hub, taps, say, &mut worked).await.unwrap_err();
    hub.ipad.store(false, Relaxed);
    (worked, why)
}

async fn talk(url: &str, here: &[String], hub: &Hub, taps: &mpsc::Sender<String>, say: &mut impl FnMut(String), worked: &mut bool) -> Result<std::convert::Infallible, String> {
    let short = Duration::from_secs(2);
    let (ws, _) = timeout(short, connect_async(url)).await.map_err(|_| "cannot connect")?.map_err(|e| e.to_string())?;
    let mut tab = Inspector { ws, id: 0, events: VecDeque::new() };
    if tab.eval("!!navigator.standalone", short).await? != true {
        return Err("the Dash page is open in Safari: open it from the Home Screen icon".into());
    }

    // Keep the page and its open screen if it is already the right version.
    let build = build();
    if tab.eval("window.Dash && Dash.build || ''", short).await? != build.as_str() {
        let write = format!("document.open();document.write({});document.close();1", js(&PAGE));
        tab.eval(&write, Duration::from_secs(8)).await?;
        let mut tries = 0;
        while tab.eval("!!window.Dash", short).await? != true {
            tries += 1;
            if tries > 30 { return Err("the page did not start".into()); }
            sleep(Duration::from_millis(100)).await;
        }
        tab.eval(&format!("Dash.build = {};1", js(&build)), short).await?;
    }

    let run = tab.eval("Dash.run", short).await?;
    let seq = tab.eval("Dash.seq()", short).await?.as_f64().unwrap_or(0.0) as u64;
    let mut filter = TapFilter { run: run.as_str().ok_or("the page has no ID")?.into(), seq };
    let id = tab.send("Console.enable", json!({})).await?;
    tab.answer(id, short).await?;
    let id = tab.send("Console.clearMessages", json!({})).await?;
    tab.answer(id, short).await?;
    let (full, mut changes) = hub.subscribe();
    tab.eval(&update(&full), short).await?;
    *worked = true;
    hub.ipad.store(true, Relaxed);
    say("dash is running".into());

    let mut beat = tokio::time::interval(BEAT);
    let mut heard = Instant::now();
    let mut ping = 0;
    let mut picture = signal(SignalKind::user_defined1()).map_err(|e| e.to_string())?;
    let mut shot = 0;
    loop {
        while let Some(m) = tab.events.pop_front() {
            if m["method"] != "Console.messageAdded" { continue; }
            let msg = &m["params"]["message"];
            let text = msg["text"].as_str().unwrap_or("");
            if let Some(tap) = filter.accept(text) {
                let _ = taps.send(tap).await;
            } else if msg["level"] == "error" {
                eprintln!("iPad: page error: {}", text.chars().take(300).collect::<String>());
            }
        }
        tokio::select! {
            m = tab.next() => {
                let m = m?;
                heard = Instant::now();
                if m["method"].is_string() {
                    tab.events.push_back(m);
                } else {
                    if m["id"] == shot && shot != 0 {
                        save_picture(m["result"]["dataURL"].as_str().unwrap_or(""));
                    }
                    let v = value(&m)?;
                    if m["id"] == ping && v != run { return Err("the page was reloaded".into()); }
                }
            }
            p = changes.recv() => match p {
                Ok(p) => { tab.start_eval(&update(&p)).await?; }
                Err(RecvError::Lagged(_)) => {
                    let (full, rx) = hub.subscribe();
                    changes = rx;
                    tab.start_eval(&update(&full)).await?;
                }
                Err(RecvError::Closed) => return Err("stopping".into()),
            },
            _ = picture.recv() => {
                shot = tab.send("Page.snapshotRect", json!({"x": 0, "y": 0, "width": 1024, "height": 768, "coordinateSystem": "Viewport"})).await?;
            }
            _ = beat.tick() => {
                if devices() != here { return Err("unplugged".into()); }
                if heard.elapsed() > SILENCE { return Err("the iPad does not answer".into()); }
                ping = tab.start_eval("window.Dash ? (Dash.ping(), Dash.run) : ''").await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_only_when_complete() {
        let full = b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\nX: y\r\n\r\n[1] tail";
        assert_eq!(http_body(full).unwrap(), b"[1] ");
        assert!(http_body(&full[..full.len() - 6]).is_none());
        assert!(http_body(b"HTTP/1.1 200 OK\r\n").is_none());
        assert!(http_body(b"HTTP/1.1 200 OK\r\nContent-Length: 18446744073709551615\r\n\r\nx").is_none());
    }

    #[test]
    fn only_our_page_is_used() {
        assert!(is_dash("data:text/html;charset=utf-8,%3C!DOCTYPE%20html%3E%3Ctitle%3EDash%3C%2Ftitle%3E"));
        assert!(!is_dash("https://example.com/?q=%3Ctitle%3EDash%3C%2Ftitle%3E"));
        assert!(!is_dash("data:text/html,hello") && !is_dash("about:blank"));
    }

    #[test]
    fn page_data_is_safe_javascript() {
        assert_eq!(js(&"a\u{2028}\"</script>"), r#""a\u2028\"</script>""#);
    }
}
