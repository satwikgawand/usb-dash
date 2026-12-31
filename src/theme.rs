//! Turns the active Omarchy theme into the dash's colors and follows theme changes.
use crate::hub::Hub;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::Duration};

const MIN_CONTRAST: f64 = 4.5;
const FIXED_AMBER: Rgb = [0xe0, 0xaf, 0x68];
const FIXED_GREEN: Rgb = [0x9e, 0xce, 0x6a];
const FIXED_BLUE: Rgb = [0x7a, 0xa2, 0xf7];

type Rgb = [u8; 3];

fn parse(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#')?;
    if h.len() < 6 || !h.is_ascii() {
        return None;
    }
    let part = |i| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

fn luminance(c: Rgb) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).round() as u8)
}

/// Moves `c` towards white or black until it is readable on all of `on`.
fn readable(c: Rgb, on: &[Rgb]) -> Rgb {
    let end = if luminance(on[0]) < 0.18 { [255; 3] } else { [0; 3] };
    (0..=50).map(|i| mix(c, end, i as f64 / 50.0)).find(|c| on.iter().all(|b| contrast(*c, *b) >= MIN_CONTRAST)).unwrap_or(end)
}

/// Hue in degrees, or None for a gray.
fn hue(c: Rgb) -> Option<f64> {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if max == 0.0 || d / max < 0.15 {
        return None;
    }
    let h = if max == r { (g - b) / d } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    Some((h * 60.0).rem_euclid(360.0))
}

fn apart(a: Rgb, b: Rgb) -> f64 {
    match (hue(a), hue(b)) {
        (Some(a), Some(b)) => { let d = (a - b).abs(); d.min(360.0 - d) }
        _ => 0.0,
    }
}

fn hue_in(c: &Rgb, from: f64, to: f64) -> bool {
    hue(*c).is_some_and(|h| (from..=to).contains(&h))
}

/// The status colors must look like amber, green and blue. Many themes name another
/// color "yellow" or "blue", so those get a fixed color instead.
pub fn colors(toml_text: &str) -> Option<Value> {
    let t: toml::Table = toml_text.parse().ok()?;
    let get = |k: &str| t.get(k).and_then(|v| v.as_str()).and_then(parse);
    let bg = get("background")?;
    let text = get("foreground")?;

    let hi = readable(get("bright_foreground").unwrap_or(text), &[bg]);
    let mut sel = get("selection").or(get("lighter_background")).unwrap_or(mix(bg, text, 0.15));
    while contrast(hi, sel) < MIN_CONTRAST && sel != bg {
        let next = mix(sel, bg, 0.2);
        sel = if next == sel { bg } else { next };
    }
    let on = [bg, sel];
    let accent = get("accent").unwrap_or(hi);
    let warn = ["yellow", "orange"].into_iter().filter_map(get).find(|c| hue_in(c, 25.0, 58.0)).unwrap_or(FIXED_AMBER);
    let ok = get("green").filter(|c| hue_in(c, 65.0, 170.0) && apart(*c, warn) >= 25.0).unwrap_or(FIXED_GREEN);
    let work = get("blue").filter(|c| hue_in(c, 160.0, 265.0) && apart(*c, ok) >= 40.0).unwrap_or(FIXED_BLUE);
    let alt = ["magenta", "cyan"].into_iter().filter_map(get)
        .max_by(|a, b| { let d = |c: Rgb| apart(c, accent).min(apart(c, work)); d(*a).total_cmp(&d(*b)) })
        .unwrap_or(accent);

    let hex = |c: Rgb| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let read = |c: Rgb| hex(readable(c, &on));
    Some(json!({
        "bg": hex(bg), "sel": hex(sel), "line": hex(get("muted").unwrap_or(mix(bg, text, 0.3))),
        "mute": read(get("dark_foreground").unwrap_or(mix(bg, text, 0.6))),
        "fg": read(get("light_foreground").unwrap_or(text)), "hi": read(hi),
        "accent": read(accent), "work": read(work), "ok": read(ok), "warn": read(warn), "alt": read(alt),
    }))
}

/// Checks once a second. Omarchy writes a new `theme.generation` on every change.
pub async fn watch(hub: Hub, current: PathBuf) {
    let file = current.join("theme/colors.toml");
    let mut seen = None;
    let mut every = tokio::time::interval(Duration::from_secs(1));
    loop {
        every.tick().await;
        let stamp = (fs::read(current.join("theme.generation")).ok(), fs::metadata(&file).and_then(|m| m.modified()).ok());
        if stamp.1.is_none() || seen.as_ref() == Some(&stamp) {
            continue;
        }
        // While a theme is being replaced the file may be gone or half written: try again next time.
        if let Some(c) = fs::read_to_string(&file).ok().and_then(|t| colors(&t)) {
            hub.set("theme", c);
            seen = Some(stamp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_themes() -> Vec<(String, Value)> {
        let mut out = vec![];
        for e in fs::read_dir("/usr/share/omarchy/themes").into_iter().flatten().flatten() {
            if let Ok(t) = fs::read_to_string(e.path().join("colors.toml")) {
                let name = e.file_name().to_string_lossy().into_owned();
                out.push((name.clone(), colors(&t).unwrap_or_else(|| panic!("{name} did not parse"))));
            }
        }
        out
    }

    #[test]
    fn every_installed_theme_is_readable_and_statuses_differ() {
        let mut bad = vec![];
        for (name, c) in all_themes() {
            let get = |k: &str| parse(c[k].as_str().unwrap()).unwrap();
            for (a, b) in [("fg", "bg"), ("hi", "bg"), ("mute", "bg"), ("accent", "bg"), ("work", "bg"), ("ok", "bg"), ("warn", "bg"), ("alt", "bg"), ("hi", "sel"), ("fg", "sel")] {
                let r = contrast(get(a), get(b));
                if r < MIN_CONTRAST { bad.push(format!("{name}: {a} on {b} is {r:.2}")); }
            }
            for (a, b) in [("warn", "ok"), ("warn", "work"), ("ok", "work")] {
                let d = apart(get(a), get(b));
                if d < 25.0 { bad.push(format!("{name}: {a} {} and {b} {} are too close ({d:.0})", c[a], c[b])); }
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    #[test]
    fn hackerman_gets_a_real_amber_but_keeps_its_own_green() {
        let c = colors("background='#0B0C16'\nforeground='#ddf7ff'\naccent='#82FB9C'\nyellow='#50f7d4'\norange='#50f7a3'\ngreen='#4fe88f'\nblue='#829dd4'\nmagenta='#86a7df'\ncyan='#7cf8f7'").unwrap();
        assert_eq!((c["warn"].as_str(), c["ok"].as_str(), c["alt"].as_str()), (Some("#e0af68"), Some("#4fe88f"), Some("#7cf8f7")));
    }

    #[test]
    fn broken_files_are_refused() {
        for t in ["", "background = ", "background='#12'", "background='#zzzzzz'\nforeground='#ffffff'", "background='#ééé'\nforeground='#ffffff'"] {
            assert!(colors(t).is_none(), "{t}");
        }
    }
}
