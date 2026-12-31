//! CPU, GPU, memory and disk for the System screen. Measured only while that screen is open.
use crate::{actions::output, hub::Hub, view::View};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, time::Duration};
use tokio::{sync::watch, time::{Instant, sleep}};

const EVERY: Duration = Duration::from_secs(2);

fn read(p: impl AsRef<Path>) -> String { fs::read_to_string(p).unwrap_or_default() }
fn number(p: impl AsRef<Path>) -> Option<u64> { read(p).trim().parse().ok() }
fn entries(p: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> { fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()) }
fn percent(part: f64, all: f64) -> u64 { if all > 0.0 { (100.0 * part / all).clamp(0.0, 100.0).round() as u64 } else { 0 } }

/// Busy and total time of all cores since the start, from /proc/stat.
fn cpu_time(stat: &str) -> (u64, u64) {
    let t: Vec<u64> = stat.lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|n| n.parse().ok()).collect();
    let total = t.iter().sum();
    (total - t.iter().skip(3).take(2).sum::<u64>(), total) // idle and waiting for the disk
}

fn cpu_temp() -> Option<u64> {
    let chip = entries("/sys/class/hwmon").find(|h| ["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&read(h.join("name")).trim()))?;
    Some((number(chip.join("temp1_input"))? + 500) / 1000)
}

/// Used and total memory in KiB. Used is what programs cannot get back.
fn memory(meminfo: &str) -> (u64, u64) {
    let get = |key: &str| meminfo.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse().ok()).unwrap_or(0);
    let total: u64 = get("MemTotal:");
    (total.saturating_sub(get("MemAvailable:")), total)
}

/// Which GPU, which program and which part of the GPU.
type Engines = HashMap<(String, String), u64>;

/// The time that one program kept the parts of the GPU busy, as its driver tells it.
fn engines(fdinfo: &str, into: &mut Engines) {
    let get = |key: &str| fdinfo.lines().find_map(|l| Some(l.strip_prefix(key)?.trim()));
    let Some(client) = get("drm-client-id:") else { return };
    let gpu = get("drm-pdev:").unwrap_or("");
    for l in fdinfo.lines() {
        let Some((name, time)) = l.strip_prefix("drm-engine-").and_then(|l| l.split_once(':')) else { continue };
        let Some(ns) = time.trim().strip_suffix(" ns").and_then(|n| n.parse().ok()) else { continue };
        into.insert((format!("{gpu} {name}"), client.into()), ns);
    }
}

/// How busy the busiest part of a GPU was. A program counts from the second time it is seen.
fn gpu_busy(before: &Engines, after: &Engines, time: Duration) -> Option<u64> {
    let mut sum: HashMap<&str, u64> = HashMap::new();
    for (key, ns) in after {
        *sum.entry(&key.0).or_default() += before.get(key).map_or(0, |b| ns.saturating_sub(*b));
    }
    sum.into_values().max().map(|ns| percent(ns as f64, time.as_nanos() as f64))
}

/// Every open graphics file of your own programs. Slow, so not each time.
fn gpu_files() -> Vec<PathBuf> {
    entries("/proc").filter(|p| p.file_name().is_some_and(|n| n.as_encoded_bytes()[0].is_ascii_digit()))
        .flat_map(|p| entries(p.join("fd")).filter(|f| fs::read_link(f).is_ok_and(|to| to.starts_with("/dev/dri"))).map(move |f| p.join("fdinfo").join(f.file_name().unwrap())))
        .collect()
}

fn cards() -> impl Iterator<Item = PathBuf> {
    entries("/sys/class/drm").filter(|p| p.file_name().and_then(|n| n.to_str()?.strip_prefix("card")).is_some_and(|n| n.parse::<u8>().is_ok()))
}

struct Sample { at: Instant, cpu: (u64, u64), engines: Engines }

fn sample(files: &[PathBuf]) -> Sample {
    let mut engines_now = Engines::new();
    for f in files { engines(&read(f), &mut engines_now); }
    Sample { at: Instant::now(), cpu: cpu_time(&read("/proc/stat")), engines: engines_now }
}

fn gpu(a: &Sample, b: &Sample) -> Value {
    // AMD has one number for it.
    let amd = cards().filter_map(|c| number(c.join("device/gpu_busy_percent"))).max();
    let Some(busy) = amd.or_else(|| gpu_busy(&a.engines, &b.engines, b.at - a.at)) else { return Value::Null };
    json!({"pct": busy, "mhz": cards().find_map(|c| number(c.join("gt/gt0/rps_act_freq_mhz")))})
}

async fn disk() -> Value {
    let text = output("df", &["-B1", "--output=used,avail,size", "/"]).await.unwrap_or_default();
    let n: Vec<f64> = text.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let [used, free, size] = n[..] else { return Value::Null };
    let gb = |n: f64| (n / (1u64 << 30) as f64).round() as u64;
    json!({"pct": percent(used, used + free), "free": gb(free), "total": gb(size)})
}

pub async fn watch(hub: Hub, mut wanted: watch::Receiver<View>) {
    loop {
        while *wanted.borrow_and_update() != View::System {
            hub.set("stats", Value::Null);
            if wanted.changed().await.is_err() { return; }
        }
        let (mut files, mut drive, mut round) = (vec![], Value::Null, 0u32);
        let mut last: Option<Sample> = None;
        while *wanted.borrow_and_update() == View::System {
            // Nobody reads this behind the idle clock or with the cable out.
            if !hub.watched() || hub.get("idle") == Some(Value::Bool(true)) {
                last = None;
                sleep(EVERY).await;
                continue;
            }
            if round.is_multiple_of(5) { files = tokio::task::spawn_blocking(gpu_files).await.unwrap_or_default(); }
            if round.is_multiple_of(15) { drive = disk().await; }
            let now = sample(&files);
            let first = last.is_none();
            if let Some(last) = &last {
                let ram = memory(&read("/proc/meminfo"));
                let gb = |kib: u64| (kib as f64 / (1 << 20) as f64 * 10.0).round() / 10.0;
                hub.set("stats", json!({
                    "cpu": {"pct": percent(now.cpu.0.saturating_sub(last.cpu.0) as f64, now.cpu.1.saturating_sub(last.cpu.1) as f64), "temp": cpu_temp()},
                    "gpu": gpu(last, &now),
                    "ram": {"pct": percent(ram.0 as f64, ram.1 as f64), "used": gb(ram.0), "total": gb(ram.1)},
                    "disk": drive,
                }));
            }
            last = Some(now);
            round = round.wrapping_add(1);
            // The first numbers need two samples. Do not let the screen wait for them.
            tokio::select! {
                _ = sleep(if first { Duration::from_millis(400) } else { EVERY }) => {}
                r = wanted.changed() => if r.is_err() { return },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_and_memory() {
        assert_eq!(cpu_time("cpu  10 1 5 80 4 0 2 0 7 7\ncpu0 1 1 1 1\n"), (18, 102));
        assert_eq!(cpu_time(""), (0, 0));
        assert_eq!(memory("MemTotal:  1000 kB\nMemFree:  10 kB\nMemAvailable:  400 kB\n"), (600, 1000));
        assert_eq!((percent(1.0, 0.0), percent(3.0, 2.0), percent(1.0, 3.0)), (0, 100, 33));
    }

    #[test]
    fn gpu_time_counts_each_program_once() {
        let info = |client: u32, render: u64| format!("pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t{client}\ndrm-pdev:\t0000:00:02.0\ndrm-engine-render:\t{render} ns\ndrm-engine-capacity-video:\t2\ndrm-engine-video:\t5 ns\n");
        let take = |list: &[(u32, u64)]| { let mut e = Engines::new(); for (c, ns) in list { engines(&info(*c, *ns), &mut e); } e };
        let second = Duration::from_secs(1);
        // Client 1 has two files. Client 3 is new, so its long past does not count.
        let (a, b) = (take(&[(1, 100_000_000), (1, 100_000_000), (2, 0)]), take(&[(1, 300_000_000), (1, 300_000_000), (2, 50_000_000), (3, 9_000_000_000)]));
        assert_eq!(gpu_busy(&a, &b, second), Some(25));
        assert_eq!(gpu_busy(&b, &a, second), Some(0));
        assert_eq!(gpu_busy(&a, &Engines::new(), second), None);
    }

    #[tokio::test]
    async fn this_laptop_has_numbers() {
        let ram = memory(&read("/proc/meminfo"));
        assert!(ram.0 > 0 && ram.0 < ram.1);
        assert!(cpu_time(&read("/proc/stat")).0 > 0);
        assert!(disk().await["pct"].as_u64().is_some_and(|p| p > 0));
    }
}
