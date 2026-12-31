//! A page behind a Web Inspector or DevTools address (a WebSocket that takes JavaScript).
//! Safari and Chromium both have one, so most adapters only need to find that address.
use super::Port;
use crate::{PAGE, hub::Fields};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::VecDeque, env, fs, hash::{DefaultHasher, Hash, Hasher}, path::Path, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, signal::unix::{SignalKind, signal}, time::{Instant, sleep, timeout}};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

const BEAT: Duration = Duration::from_secs(2);
const SILENCE: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, PartialEq)]
pub enum Dialect {
    /// Safari on iOS.
    WebKit,
    /// Chrome and other Chromium browsers.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    Chromium,
}

pub struct Target<'a> {
    pub url: &'a str,
    pub dialect: Dialect,
    /// A JavaScript test that the page has to pass, and what to say if it does not.
    pub must: Option<(&'a str, &'a str)>,
    /// Is the device still plugged in? Asked every 2 seconds.
    pub here: &'a (dyn Fn() -> bool + Sync),
}

/// The list of pages that both browsers serve at /json.
pub async fn get_json(port: u16) -> Result<Value, String> {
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
pub fn is_dash(url: &str) -> bool {
    url.starts_with("data:text/html") && url.contains("%3Ctitle%3EDash%3C%2Ftitle%3E")
}

/// The addresses of the dash pages in such a list.
pub fn dash_pages(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten()
        .filter(|p| is_dash(p["url"].as_str().unwrap_or("")))
        .filter_map(|p| p["webSocketDebuggerUrl"].as_str().filter(|u| !u.is_empty()).map(String::from)).collect()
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
        timeout(SILENCE, self.ws.send(Message::Text(text.into()))).await.map_err(|_| "the page does not answer")?.map_err(|e| e.to_string())?;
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
        timeout(wait, get).await.map_err(|_| "the page does not answer".to_string())?
    }

    async fn eval(&mut self, js: &str, wait: Duration) -> Result<Value, String> {
        let id = self.start_eval(js).await?;
        value(&self.answer(id, wait).await?)
    }
}

fn value(m: &Value) -> Result<Value, String> {
    if m["error"].is_object() || m["result"]["wasThrown"] == true || m["result"]["exceptionDetails"].is_object() {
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
fn save_picture(answer: &Value) {
    let data = answer["dataURL"].as_str().and_then(|u| u.split(',').nth(1)).or(answer["data"].as_str()).unwrap_or("");
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        let _ = fs::write(Path::new(&dir).join("usb-dash-shot.b64"), data);
    }
}

/// The text and level of a console message.
fn console(event: &Value) -> Option<(&str, &str)> {
    let p = &event["params"];
    match event["method"].as_str()? {
        "Console.messageAdded" => Some((p["message"]["text"].as_str()?, p["message"]["level"].as_str().unwrap_or(""))),
        "Runtime.consoleAPICalled" => Some((p["args"][0]["value"].as_str()?, p["type"].as_str().unwrap_or(""))),
        _ => None,
    }
}

/// Puts the dash on the page and runs it until the link breaks. Returns whether it ever worked, and why it ended.
pub async fn run(port: &Port, target: Target<'_>) -> (bool, String) {
    let mut worked = false;
    let why = talk(port, target, &mut worked).await.unwrap_err();
    (worked, why)
}

async fn talk(port: &Port, target: Target<'_>, worked: &mut bool) -> Result<std::convert::Infallible, String> {
    let short = Duration::from_secs(2);
    let (ws, _) = timeout(short, connect_async(target.url)).await.map_err(|_| "cannot connect")?.map_err(|e| e.to_string())?;
    let mut tab = Inspector { ws, id: 0, events: VecDeque::new() };
    if let Some((test, why)) = target.must && tab.eval(test, short).await? != true {
        return Err(why.into());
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
    for method in match target.dialect {
        Dialect::WebKit => ["Console.enable", "Console.clearMessages"],
        Dialect::Chromium => ["Runtime.enable", "Runtime.discardConsoleEntries"],
    } {
        let id = tab.send(method, json!({})).await?;
        tab.answer(id, short).await?;
    }
    let mut session = port.open(run.as_str().ok_or("the page has no ID")?, seq);
    let first = session.update().await.ok_or("stopping")?;
    tab.eval(&update(&first), short).await?;
    *worked = true;
    port.log("dash is running");

    let mut beat = tokio::time::interval(BEAT);
    let mut heard = Instant::now();
    let (mut ping, mut shot) = (0, 0);
    let mut picture = signal(SignalKind::user_defined1()).map_err(|e| e.to_string())?;
    loop {
        while let Some(m) = tab.events.pop_front() {
            let Some((text, level)) = console(&m) else { continue };
            if !session.tap(text).await && level == "error" {
                port.log(&format!("page error: {}", text.chars().take(300).collect::<String>()));
            }
        }
        tokio::select! {
            m = tab.next() => {
                let m = m?;
                heard = Instant::now();
                if m["method"].is_string() {
                    tab.events.push_back(m);
                } else {
                    if m["id"] == shot && shot != 0 { save_picture(&m["result"]); }
                    let v = value(&m)?;
                    if m["id"] == ping && v != run { return Err("the page was reloaded".into()); }
                }
            }
            p = session.update() => { tab.start_eval(&update(&p.ok_or("stopping")?)).await?; }
            _ = picture.recv() => {
                shot = match target.dialect {
                    Dialect::WebKit => {
                        let size = tab.eval("[innerWidth, innerHeight].join()", short).await?;
                        let (w, h) = size.as_str().and_then(|s| s.split_once(',')).ok_or("the page has no size")?;
                        let (w, h) = (w.parse().unwrap_or(1024), h.parse().unwrap_or(768));
                        let (w, h): (u32, u32) = (w, h);
                        tab.send("Page.snapshotRect", json!({"x": 0, "y": 0, "width": w, "height": h, "coordinateSystem": "Viewport"})).await?
                    }
                    Dialect::Chromium => tab.send("Page.captureScreenshot", json!({})).await?,
                };
            }
            _ = beat.tick() => {
                if !(target.here)() { return Err("unplugged".into()); }
                if heard.elapsed() > SILENCE { return Err("the page does not answer".into()); }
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
