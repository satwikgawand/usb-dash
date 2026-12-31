//! The active player, through MPRIS on D-Bus, and the laptop volume.
use crate::{actions, hub::Hub};
use base64::Engine;
use futures_util::StreamExt;
use serde_json::{Value, json};
use image::ImageDecoder;
use std::{collections::HashMap, fs, io::Cursor, path::{Path, PathBuf}, process::Stdio, time::{Duration, SystemTime}};
use tokio::{io::{AsyncBufReadExt, BufReader}, process::Command, sync::mpsc, time::{Instant, MissedTickBehavior, interval, sleep}};
use zbus::{Connection, MatchRule, MessageStream, fdo, message, zvariant::OwnedValue};

const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const SITE: &str = "https://music.youtube.com/";
/// The page shows progress in this many steps, so it only needs an update for each step.
const STEPS: f64 = 20.0;

#[derive(Clone, Debug, PartialEq, Default)]
struct Track { bus: String, player: String, title: String, artist: String, art: String, youtube: bool, playing: bool, length: f64, position: f64 }

/// Everything a player says about itself, or None if it has nothing to play.
fn track(bus: &str, identity: &str, props: &HashMap<String, OwnedValue>) -> Option<Track> {
    let status: &str = props.get("PlaybackStatus")?.downcast_ref().ok()?;
    let meta: HashMap<String, OwnedValue> = props.get("Metadata").and_then(|m| m.try_clone().ok()?.try_into().ok()).unwrap_or_default();
    let text = |k: &str| meta.get(k).and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default();
    let artist = meta.get("xesam:artist").and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok()).unwrap_or_default().join(", ");
    // Some players use other number types than the standard says.
    let micros = |v: Option<&OwnedValue>| v.and_then(|v| {
        v.downcast_ref::<i64>().ok().map(|n| n as f64).or_else(|| v.downcast_ref::<u64>().ok().map(|n| n as f64)).or_else(|| v.downcast_ref::<f64>().ok())
    }).unwrap_or(0.0).max(0.0) / 1e6;
    let title = text("xesam:title");
    if status == "Stopped" || title.is_empty() {
        return None;
    }
    let youtube = text("xesam:url").starts_with(SITE);
    Some(Track {
        bus: bus.into(),
        player: if youtube { "YouTube Music".into() } else { identity.chars().take(20).collect() },
        title, artist, art: text("mpris:artUrl"), youtube, playing: status == "Playing",
        length: micros(meta.get("mpris:length")), position: micros(props.get("Position")),
    })
}

/// YouTube Music first, then a player that is playing, then the one shown before.
fn choose(mut all: Vec<Track>, before: &str) -> Option<Track> {
    all.sort_by_key(|t| (!t.youtube, !t.playing, t.bus != before));
    all.into_iter().next()
}

/// "Volume: 0.45 [MUTED]" to what the page shows.
fn volume(text: &str) -> Option<Value> {
    let n: f64 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(if text.contains("MUTED") { json!("Off") } else { json!((n * 100.0).round() as i64) })
}

fn file_of(url: &str) -> Option<PathBuf> {
    let raw = url.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = (raw[i] == b'%').then(|| raw.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())).flatten();
        out.push(hex.unwrap_or(raw[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    let path = PathBuf::from(String::from_utf8(out).ok()?);
    path.is_absolute().then_some(path)
}

/// A picture in exactly this size, small enough for the old iPad.
pub fn jpeg(file: &Path, width: u32, height: u32) -> Option<String> {
    let mut reader = image::ImageReader::new(Cursor::new(fs::read(file).ok()?)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(6000), Some(6000), Some(160 << 20));
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().ok()?; // phone photos are often stored sideways
    let mut full = image::DynamicImage::from_decoder(decoder).ok()?;
    full.apply_orientation(turn);
    let small = full.resize_to_fill(width, height, image::imageops::FilterType::Triangle).into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&small).ok()?;
    Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

type Stamp = (PathBuf, SystemTime, u64);

struct Music {
    hub: Hub,
    bus: Connection,
    now: Option<Track>,
    /// When `now.position` was read.
    read_at: Instant,
    volume: Value,
    art: Option<Stamp>,
}

impl Music {
    async fn players(&self) -> zbus::Result<Vec<Track>> {
        let dbus = fdo::DBusProxy::new(&self.bus).await?;
        let mut out = vec![];
        for name in dbus.list_names().await?.iter().map(|n| n.as_str()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.")) {
            let Ok(p) = fdo::PropertiesProxy::builder(&self.bus).destination(name)?.path(PATH)?.build().await else { continue };
            // A player that hangs must not stop the others.
            let ask = async {
                let props = p.get_all(PLAYER.try_into().unwrap()).await.ok()?;
                let who = p.get(ROOT.try_into().unwrap(), "Identity").await.ok().and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_else(|| "Music".into());
                track(name, &who, &props)
            };
            if let Ok(Some(t)) = tokio::time::timeout(Duration::from_secs(1), ask).await { out.push(t); }
        }
        Ok(out)
    }

    async fn refresh(&mut self) -> zbus::Result<()> {
        let before = self.now.as_ref().map(|t| t.bus.clone()).unwrap_or_default();
        self.now = choose(self.players().await?, &before);
        self.read_at = Instant::now();
        self.refresh_cover().await;
        self.show();
        Ok(())
    }

    async fn refresh_cover(&mut self) {
        let file = self.now.as_ref().and_then(|t| file_of(&t.art));
        let stamp = file.and_then(|f| { let m = fs::metadata(&f).ok().filter(|m| m.is_file() && m.len() < 20 << 20)?; Some((f, m.modified().ok()?, m.len())) });
        if stamp == self.art && self.art.is_some() { return; }
        let made = match &stamp {
            Some((f, ..)) => { let f = f.clone(); tokio::task::spawn_blocking(move || jpeg(&f, 300, 300)).await.ok().flatten() }
            None => None,
        };
        // A half-written file fails here and is tried again at the next refresh.
        self.art = stamp.filter(|_| made.is_some());
        self.hub.set("cover", made.map_or(Value::Null, Value::from));
    }

    fn show(&self) {
        let Some(t) = &self.now else { return self.hub.set("music", Value::Null) };
        let at = t.position + if t.playing { self.read_at.elapsed().as_secs_f64() } else { 0.0 };
        let step = if t.length > 0.0 { (STEPS * at / t.length).floor().clamp(0.0, STEPS) } else { 0.0 };
        self.hub.set("music", json!({"player": t.player, "title": t.title, "artist": t.artist, "playing": t.playing, "pos": step, "len": STEPS, "vol": self.volume}));
    }

    async fn read_volume(&mut self) {
        if let Some(v) = actions::output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).await.and_then(|t| volume(&t)) {
            self.volume = v;
            self.show();
        }
    }

    async fn call(&self, interface: &str, method: &str) {
        if let Some(t) = &self.now {
            let call = self.bus.call_method(Some(t.bus.as_str()), PATH, Some(interface), method, &());
            let _ = tokio::time::timeout(Duration::from_secs(1), call).await;
        }
    }

    async fn tap(&mut self, id: &str) {
        const SINK: &str = "@DEFAULT_AUDIO_SINK@";
        match id {
            "music.toggle" => self.call(PLAYER, "PlayPause").await,
            "music.next" => self.call(PLAYER, "Next").await,
            "music.prev" => self.call(PLAYER, "Previous").await,
            "music.vol.up" => {
                actions::output("wpctl", &["set-mute", SINK, "0"]).await;
                actions::output("wpctl", &["set-volume", "-l", "1.0", SINK, "5%+"]).await;
                self.read_volume().await;
            }
            "music.vol.down" => {
                actions::output("wpctl", &["set-volume", SINK, "5%-"]).await;
                self.read_volume().await;
            }
            "music.open" => self.open().await,
            _ => {}
        }
    }

    /// Shows the player's window, or opens YouTube Music in the default browser.
    async fn open(&self) {
        if let Some(t) = self.now.as_ref().filter(|t| t.youtube) {
            self.call(ROOT, "Raise").await;
            let pid = async { fdo::DBusProxy::new(&self.bus).await.ok()?.get_connection_unix_process_id(t.bus.as_str().try_into().ok()?).await.ok() }.await;
            let note = actions::focus(pid, None).await.err().unwrap_or("Opened YouTube Music");
            return self.hub.flash("note", json!(note));
        }
        self.hub.flash("note", json!("Opening YouTube Music"));
        let hub = self.hub.clone();
        // It starts the browser outside this service, so a restart of the dash does not close it.
        tokio::spawn(async move {
            let run = Command::new("omarchy-launch-browser").arg(SITE).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().await;
            if !run.is_ok_and(|s| s.success()) { hub.flash("note", json!("Cannot open the browser")); }
        });
    }
}

/// Sends a message whenever the volume or the audio device changes. This is a task of
/// its own, so that nothing cancels the wait before it tries again.
async fn volume_events(tx: mpsc::Sender<()>) {
    loop {
        let child = Command::new("pactl").arg("subscribe").env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn();
        if let Ok(mut child) = child && let Some(out) = child.stdout.take() {
            let _ = tx.try_send(());
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                // One waiting message is enough: the reader asks for the newest value.
                if l.contains(" on sink #") || l.contains(" on server") { let _ = tx.try_send(()); }
            }
        }
        // The sound server restarted, or pactl is missing.
        sleep(Duration::from_secs(5)).await;
    }
}

async fn run(hub: Hub, taps: &mut mpsc::Receiver<String>, volume: &mut mpsc::Receiver<()>) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let changes = MatchRule::builder().msg_type(message::Type::Signal).path(PATH)?.build();
    let owners = MatchRule::builder().msg_type(message::Type::Signal).sender("org.freedesktop.DBus")?.member("NameOwnerChanged")?.arg0ns(ROOT)?.build();
    let mut changes = MessageStream::for_match_rule(changes, &bus, Some(64)).await?;
    let mut owners = MessageStream::for_match_rule(owners, &bus, Some(64)).await?;
    let mut m = Music { hub, bus, now: None, read_at: Instant::now(), volume: json!("--"), art: None };
    m.read_volume().await;
    m.refresh().await?;

    let mut every = interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // Players send several signals for one change, and the cover file can come a moment later.
    let mut again: Vec<Instant> = vec![];
    loop {
        let due = again.iter().min().copied();
        tokio::select! {
            s = changes.next() => { if s.is_none() { return Ok(()); } again = vec![Instant::now() + Duration::from_millis(60), Instant::now() + Duration::from_millis(1500)]; }
            s = owners.next() => { if s.is_none() { return Ok(()); } again = vec![Instant::now() + Duration::from_millis(60), Instant::now() + Duration::from_millis(1500)]; }
            _ = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                again.retain(|t| *t > Instant::now());
                m.refresh().await?;
            }
            Some(()) = volume.recv() => m.read_volume().await,
            Some(id) = taps.recv() => m.tap(&id).await,
            _ = every.tick() => {
                if m.now.as_ref().is_some_and(|t| t.playing) {
                    if m.read_at.elapsed() > Duration::from_secs(10) { m.refresh().await?; } else { m.show(); }
                }
            }
        }
    }
}

pub async fn watch(hub: Hub, mut taps: mpsc::Receiver<String>) {
    let (tx, mut volume) = mpsc::channel(1);
    tokio::spawn(volume_events(tx));
    loop {
        if let Err(e) = run(hub.clone(), &mut taps, &mut volume).await { eprintln!("music: {e}"); }
        hub.set("music", Value::Null);
        sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value as V;

    fn props(status: &str, url: &str, title: &str) -> HashMap<String, OwnedValue> {
        let o = |v: V| v.try_to_owned().unwrap();
        let meta: HashMap<String, OwnedValue> = [
            ("xesam:title", V::from(title)), ("xesam:artist", V::from(vec!["A", "B"])), ("xesam:url", V::from(url)), ("mpris:length", V::from(200_000_000i64)),
        ].into_iter().map(|(k, v)| (k.to_string(), o(v))).collect();
        [("PlaybackStatus".into(), o(V::from(status))), ("Metadata".into(), o(V::from(meta))), ("Position".into(), o(V::from(50_000_000i64)))].into()
    }

    #[test]
    fn reads_a_player() {
        let t = track("bus", "Mozilla firefox", &props("Playing", "https://music.youtube.com/watch?v=1", "Song")).unwrap();
        assert_eq!((t.player.as_str(), t.artist.as_str(), t.length, t.position, t.playing), ("YouTube Music", "A, B", 200.0, 50.0, true));
        assert!(!track("bus", "x", &props("Paused", "https://evil.test/https://music.youtube.com/", "Song")).unwrap().youtube);
        assert_eq!(track("bus", "x", &props("Stopped", "", "Song")), None);
        assert_eq!(track("bus", "x", &props("Playing", "", "")), None);
        assert_eq!(track("bus", "x", &HashMap::new()), None);
    }

    #[test]
    fn youtube_music_then_playing_then_the_last_one() {
        let t = |bus: &str, youtube, playing| Track { bus: bus.into(), youtube, playing, ..Default::default() };
        let pick = |l: Vec<Track>, before: &str| choose(l, before).unwrap().bus;
        assert_eq!(pick(vec![t("a", false, true), t("yt", true, false)], "a"), "yt");
        assert_eq!(pick(vec![t("a", false, false), t("b", false, true)], "a"), "b");
        assert_eq!(pick(vec![t("a", false, false), t("b", false, false)], "b"), "b");
        assert_eq!(choose(vec![], "a"), None);
    }

    #[test]
    fn volume_text_and_file_urls() {
        assert_eq!(volume("Volume: 0.45\n"), Some(json!(45)));
        assert_eq!(volume("Volume: 0.45 [MUTED]\n"), Some(json!("Off")));
        assert_eq!(volume("nothing"), None);
        assert_eq!(file_of("file:///a%20b/c%C3%A9%zz.png"), Some("/a b/cé%zz.png".into()));
        assert_eq!((file_of("https://x.test/a.png"), file_of("file://a.png")), (None, None));
    }

    #[test]
    fn covers_become_small_jpegs() {
        let dir = std::env::temp_dir().join(format!("dash-cover-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (good, bad) = (dir.join("a.png"), dir.join("b.png"));
        image::RgbaImage::from_pixel(640, 360, image::Rgba([200, 30, 30, 255])).save(&good).unwrap();
        fs::write(&bad, b"\x89PNG\r\n\x1a\nbroken").unwrap();
        let url = jpeg(&good, 300, 300).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(url.strip_prefix("data:image/jpeg;base64,").unwrap()).unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (300, 300));
        assert!(jpeg(&bad, 300, 300).is_none() && jpeg(&dir.join("none"), 300, 300).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
