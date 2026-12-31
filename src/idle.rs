//! The idle screen: when nobody used the laptop or the iPad for a while.
use crate::{config::Config, hub::Hub, music};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}, sync::{Arc, Mutex}, time::Duration};
use tokio::{sync::watch, time::{Instant, sleep}};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, globals::{GlobalListContents, registry_queue_init}, protocol::{wl_registry, wl_seat}};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1::{self, ExtIdleNotificationV1}, ext_idle_notifier_v1::ExtIdleNotifierV1};

const PHOTO_TIME: Duration = Duration::from_secs(60);

/// Hyprland tells this when the keyboard, mouse and touchpad go quiet, and when they are back.
struct Laptop(watch::Sender<bool>);

impl Dispatch<ExtIdleNotificationV1, ()> for Laptop {
    fn event(me: &mut Self, _: &ExtIdleNotificationV1, e: ext_idle_notification_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            ext_idle_notification_v1::Event::Idled => { me.0.send_replace(true); }
            ext_idle_notification_v1::Event::Resumed => { me.0.send_replace(false); }
            _ => {}
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Laptop {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_seat::WlSeat, ()> for Laptop {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ExtIdleNotifierV1, ()> for Laptop {
    fn event(_: &mut Self, _: &ExtIdleNotifierV1, _: <ExtIdleNotifierV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// Blocks until the connection ends or `stop` says so.
fn listen(tx: watch::Sender<bool>, after: Duration, stop: &dyn Fn() -> bool) -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Laptop>(&conn)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ())?;
    let notifier: ExtIdleNotifierV1 = globals.bind(&qh, 1..=2, ())?;
    let ms = after.as_millis() as u32;
    // Version 2 also counts real input only: a playing video does not keep the screen "busy".
    let _n = if notifier.version() >= 2 { notifier.get_input_idle_notification(ms, &seat, &qh, ()) } else { notifier.get_idle_notification(ms, &seat, &qh, ()) };
    let mut me = Laptop(tx);
    while !stop() { queue.blocking_dispatch(&mut me)?; }
    Ok(())
}

/// The time of the last tap on the iPad or in the preview.
#[derive(Clone)]
pub struct Touch(Arc<Mutex<Instant>>);

impl Touch {
    pub fn new() -> Self { Touch(Arc::new(Mutex::new(Instant::now()))) }
    pub fn now(&self) { *self.0.lock().unwrap() = Instant::now(); }
    fn ago(&self) -> Duration { self.0.lock().unwrap().elapsed() }
}

fn photos(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "webp"].contains(&e.to_lowercase().as_str()))).collect();
    list.sort();
    list
}

pub async fn watch(hub: Hub, config: watch::Receiver<Config>, touch: Touch) {
    let (tx, quiet) = watch::channel(false);
    let mut after = 0;
    let mut shown: Option<Instant> = None;
    let mut next = 0;
    loop {
        let c = config.borrow().clone();
        if c.idle_minutes != after {
            after = c.idle_minutes;
            tx.send_replace(false);
            if after > 0 {
                let (tx, config) = (tx.clone(), config.clone());
                std::thread::spawn(move || {
                    let old = || config.borrow().idle_minutes != after;
                    while !old() {
                        if let Err(e) = listen(tx.clone(), Duration::from_secs(after as u64 * 60), &old) { eprintln!("idle: {e}"); }
                        std::thread::sleep(Duration::from_secs(5));
                    }
                });
            }
        }
        let idle = after > 0 && *quiet.borrow() && touch.ago() >= Duration::from_secs(after as u64 * 60);
        hub.set("idle", idle.into());
        if !idle || c.photos.is_none() {
            shown = None;
            hub.set("photo", Value::Null);
        } else if shown.is_none_or(|t| t.elapsed() >= PHOTO_TIME) {
            shown = Some(Instant::now());
            let list = photos(c.photos.as_ref().unwrap());
            // Skip files that are not pictures, but do not try a whole folder of them.
            for _ in 0..list.len().min(5) {
                let file = list[next % list.len()].clone();
                next += 1;
                if let Ok(Some(p)) = tokio::task::spawn_blocking(move || music::jpeg(&file, 1024, 768)).await {
                    hub.set("photo", p.into());
                    break;
                }
            }
        }
        sleep(Duration::from_millis(500)).await;
    }
}
