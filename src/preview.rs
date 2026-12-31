//! The web server, on 127.0.0.1 only: the live dash in a laptop browser, and status reports from agents.
use crate::{PAGE, agents::{Agents, Question, Report}, hub::{Hub, TapFilter}};
use axum::{Router, body::Bytes, extract::{DefaultBodyLimit, Path, Request, State, ws::{Message, WebSocket, WebSocketUpgrade}}, http::{StatusCode, header}, middleware::{self, Next}, response::{IntoResponse, Response}, routing::{get, post}};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::{broadcast::error::RecvError, mpsc}};

const BRIDGE: &str = r#"<script>(function () {
  var log = console.log.bind(console), ws;
  console.log = function (t) { log(t); if (ws && ws.readyState === 1 && String(t).indexOf('DASH:') === 0) { ws.send(t); } };
  function go() {
    ws = new WebSocket('ws://' + location.host + '/ws');
    ws.onopen = function () { ws.send(JSON.stringify({ run: Dash.run, seq: Dash.seq() })); };
    ws.onmessage = function (e) { Dash.update(JSON.parse(e.data)); };
    ws.onclose = function () { setTimeout(go, 1000); };
  }
  go();
}());</script></body>"#;

#[derive(Clone)]
struct App {
    hub: Hub,
    taps: mpsc::Sender<String>,
    agents: Agents,
    secret: Arc<str>,
    hosts: Arc<[String; 2]>,
}

/// Other websites must not reach this through the browser: the Host has to be ours,
/// and so does the Origin when there is one.
async fn guard(State(app): State<App>, req: Request, next: Next) -> Response {
    if allowed(&app, &req) { next.run(req).await } else { StatusCode::FORBIDDEN.into_response() }
}

fn allowed(app: &App, req: &Request) -> bool {
    let head = |name| req.headers().get(name).map(|v| v.to_str().unwrap_or("?").to_string());
    let host_ok = head(header::HOST).is_some_and(|h| app.hosts.contains(&h));
    let origin_ok = match head(header::ORIGIN) {
        Some(o) => app.hosts.iter().any(|h| o == format!("http://{h}")),
        None => req.uri().path() != "/ws",
    };
    host_ok && origin_ok
}

async fn index() -> impl IntoResponse {
    let page = PAGE.replacen("</body>", BRIDGE, 1);
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store"), (header::X_FRAME_OPTIONS, "DENY")], page)
}

async fn status(State(app): State<App>, Path(secret): Path<String>, body: Bytes) -> StatusCode {
    if secret != *app.secret { return StatusCode::NOT_FOUND; }
    match serde_json::from_slice::<Report>(&body) {
        Ok(r) => { app.agents.report(r); StatusCode::NO_CONTENT }
        Err(_) => StatusCode::BAD_REQUEST,
    }
}

/// Claude Code's PermissionRequest hook waits here. The answer is "allow", "deny" or nothing.
async fn ask(State(app): State<App>, Path(secret): Path<String>, body: Bytes) -> Result<&'static str, StatusCode> {
    if secret != *app.secret { return Err(StatusCode::NOT_FOUND); }
    let q = serde_json::from_slice::<Question>(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(match app.agents.ask(q).await { Some(true) => "allow", Some(false) => "deny", None => "" })
}

/// Only a finger on the iPad may answer for you. Any program on the laptop, an agent too,
/// could send taps to the preview.
fn allowed_here(id: &str) -> bool { crate::testing() || !id.starts_with("ask.") }

async fn socket(State(app): State<App>, up: WebSocketUpgrade) -> Response {
    up.max_message_size(4096).on_upgrade(move |ws| async move { let _ = serve(ws, app).await; })
}

async fn serve(mut ws: WebSocket, app: App) -> Result<(), axum::Error> {
    let Some(Ok(Message::Text(hello))) = ws.recv().await else { return Ok(()) };
    let hello: serde_json::Value = serde_json::from_str(&hello).unwrap_or_default();
    let mut filter = TapFilter { run: hello["run"].as_str().unwrap_or("").into(), seq: hello["seq"].as_u64().unwrap_or(0) };
    let (mut full, mut rx) = app.hub.subscribe();
    ws.send(Message::Text(serde_json::to_string(&full).unwrap().into())).await?;
    let mut beat = tokio::time::interval(Duration::from_secs(2));
    loop {
        let text = tokio::select! {
            m = ws.recv() => match m {
                Some(Ok(Message::Text(t))) => { if let Some(id) = filter.accept(&t).filter(|id| allowed_here(id)) { let _ = app.taps.send(id).await; } continue; }
                Some(Ok(_)) => continue,
                _ => return Ok(()),
            },
            p = rx.recv() => match p {
                Ok(p) => serde_json::to_string(&*p).unwrap(),
                Err(RecvError::Lagged(_)) => { (full, rx) = app.hub.subscribe(); serde_json::to_string(&full).unwrap() }
                Err(RecvError::Closed) => return Ok(()),
            },
            _ = beat.tick() => { ws.send(Message::Ping(Bytes::new())).await?; "{}".into() }
        };
        ws.send(Message::Text(text.into())).await?;
    }
}

pub async fn serve_http(listener: TcpListener, hub: Hub, taps: mpsc::Sender<String>, agents: Agents, secret: &str) -> std::io::Result<()> {
    let port = listener.local_addr()?.port();
    let app = App { hub, taps, agents, secret: secret.into(), hosts: Arc::new([format!("127.0.0.1:{port}"), format!("localhost:{port}")]) };
    let router = Router::new().route("/", get(index)).route("/ws", get(socket))
        .route("/status/{secret}", post(status)).route("/ask/{secret}", post(ask)).layer(DefaultBodyLimit::max(64 << 10))
        .layer(middleware::from_fn_with_state(app.clone(), guard)).with_state(app);
    axum::serve(listener, router).await
}
