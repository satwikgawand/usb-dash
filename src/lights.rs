//! Which macro buttons are on. The laptop's real state counts, not the last tap.
use crate::{actions, config::Config, hub::Hub};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{sync::{Notify, watch}, time::{sleep, timeout}};

async fn lit(config: &Config) -> Value {
    let checks = config.macros.iter().filter(|m| !m.on.is_empty()).map(|m| async move {
        actions::output("sh", &["-c", &m.on]).await.map(|_| json!(m.id))
    });
    futures_util::future::join_all(checks).await.into_iter().flatten().collect()
}

pub async fn watch(hub: Hub, mut config: watch::Receiver<Config>, tapped: Arc<Notify>) {
    loop {
        // Each round starts a few programs, so not when nobody sees the lights.
        if hub.watched() && hub.get("idle") != Some(Value::Bool(true)) {
            let now = config.borrow_and_update().clone();
            hub.set("lit", lit(&now).await);
        }
        tokio::select! {
            r = config.changed() => if r.is_err() { return },
            r = timeout(Duration::from_secs(5), tapped.notified()) => if r.is_ok() {
                // Some commands need a moment. The next round comes soon enough for slower ones.
                sleep(Duration::from_millis(150)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn on_is_what_the_check_says() {
        let m = |id: &str, on: &str| format!("[[macro]]\nid='{id}'\nlabel='X'\ncommand='true'\n{on}\n");
        let c = crate::config::parse(&[m("a", "on='true'"), m("b", "on='false'"), m("c", ""), m("d", "on='no-such-program-x'"), m("e", "on='test 1 = 1'")].concat()).unwrap();
        assert_eq!(lit(&c).await, json!(["a", "e"]));
    }
}
