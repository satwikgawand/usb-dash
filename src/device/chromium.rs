//! A Chromium browser with a debug port on this laptop. It is the test device (test/device/), and a
//! short example of an adapter. Only in debug builds, and only with USB_DASH_CHROMIUM=<port>.
use super::{Port, Profile, inspector::{self, Dialect, Target, dash_pages, get_json}};
use std::time::Duration;

/// Any program on the laptop can use the debug port and press buttons, so no permission questions.
pub static PROFILE: Profile = Profile { name: "test device", approve: false };

pub fn debug_port() -> Option<u16> {
    std::env::var("USB_DASH_CHROMIUM").ok()?.parse().ok()
}

pub async fn run(port: Port, debug: u16) {
    loop {
        match get_json(debug).await.map(|list| dash_pages(&list)) {
            Err(_) => port.log("not connected"),
            Ok(pages) if pages.is_empty() => port.log("connected, but the Dash page is not open"),
            Ok(pages) => for url in pages {
                let (_, why) = inspector::run(&port, Target { url: &url, dialect: Dialect::Chromium, must: None, here: &|| true }).await;
                port.log(&format!("link lost: {why}"));
            },
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
