//! The Hyprland workspaces.
use crate::{actions::{ask, awake, output}, hub::Hub};
use serde_json::json;
use std::{env, path::PathBuf, time::Duration};
use tokio::{io::{AsyncBufReadExt, BufReader}, net::UnixStream, time::{sleep, timeout}};

/// 1 to 5 like the Omarchy bar, plus others that are in use. At most 6 fit.
fn shown(used: &[i64], active: i64) -> Vec<i64> {
    let mut list: Vec<i64> = (1..=5).chain(used.iter().copied().filter(|n| (1..=99).contains(n))).collect();
    list.sort();
    list.dedup();
    while list.len() > 6 {
        let i = list.iter().rposition(|n| *n != active && !used.contains(n)).or_else(|| list.iter().rposition(|n| *n != active)).unwrap();
        list.remove(i);
    }
    list
}

async fn refresh(hub: &Hub) {
    let (Some(all), Some(now)) = (ask(&["workspaces"]).await, ask(&["activeworkspace"]).await) else { return };
    let used: Vec<i64> = all.as_array().into_iter().flatten().filter_map(|w| w["id"].as_i64()).collect();
    let active = now["id"].as_i64().unwrap_or(0);
    hub.set("ws", json!({"active": active, "list": shown(&used, active)}));
}

pub async fn watch(hub: Hub) {
    let socket = env::var("XDG_RUNTIME_DIR").ok().zip(env::var("HYPRLAND_INSTANCE_SIGNATURE").ok())
        .map(|(dir, id)| PathBuf::from(dir).join("hypr").join(id).join(".socket2.sock"));
    let Some(socket) = socket else { return eprintln!("workspaces: Hyprland is not running") };
    loop {
        if let Ok(s) = UnixStream::connect(&socket).await {
            refresh(&hub).await;
            let mut lines = BufReader::new(s).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                let kind = l.split(">>").next().unwrap_or("");
                if !kind.contains("workspace") && !kind.contains("mon") { continue; }
                // One switch sends several events. Take them all, then ask once.
                while let Ok(Ok(Some(_))) = timeout(Duration::from_millis(15), lines.next_line()).await {}
                refresh(&hub).await;
            }
        }
        sleep(Duration::from_secs(3)).await;
    }
}

/// `id` is one of the buttons shown now. Anything else does nothing.
pub async fn open(hub: &Hub, id: &str) -> Result<(), &'static str> {
    let known = hub.get("ws").and_then(|w| w["list"].as_array()?.iter().find_map(|n| n.as_i64().filter(|n| n.to_string() == id)));
    let Some(n) = known else { return Ok(()) };
    awake().await?;
    output("hyprctl", &["dispatch", &format!("hl.dsp.focus({{ workspace = \"{n}\" }})")]).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_active_one_is_always_there_and_at_most_six() {
        assert_eq!(shown(&[1], 1), [1, 2, 3, 4, 5]);
        assert_eq!(shown(&[1, 7], 7), [1, 2, 3, 4, 5, 7]);
        assert_eq!(shown(&[1, 7, 8, 9], 9), [1, 2, 3, 7, 8, 9]);
        assert_eq!(shown(&[1, 2, 3, 4, 5, 6, 7, 8, 9], 9), [1, 2, 3, 4, 5, 9]);
        assert_eq!(shown(&[-99, 1, 500], -99), [1, 2, 3, 4, 5]);
    }
}
