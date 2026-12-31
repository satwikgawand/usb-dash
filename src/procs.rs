//! Small helpers around /proc.
use std::fs;

pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    /// Seconds after boot.
    pub started: f64,
}

pub fn get(pid: u32) -> Option<Proc> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in brackets and may itself contain brackets and spaces.
    let (open, close) = (stat.find('(')?, stat.rfind(')')?);
    let rest: Vec<&str> = stat[close + 1..].split_whitespace().collect();
    Some(Proc { pid, parent: rest.get(1)?.parse().ok()?, name: stat[open + 1..close].into(), started: rest.get(19)?.parse::<f64>().ok()? / 100.0 })
}

/// The process itself, its parent, and so on.
pub fn ancestors(pid: u32) -> Vec<Proc> {
    let mut out = vec![];
    let mut next = pid;
    while next > 1 && out.len() < 64 {
        let Some(p) = get(next) else { break };
        next = p.parent;
        out.push(p);
    }
    out
}

pub fn all() -> Vec<Proc> {
    fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| get(e.file_name().to_str()?.parse().ok()?)).collect()
}

pub fn uptime() -> f64 {
    fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split(' ').next()?.parse().ok()).unwrap_or(0.0)
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\'' | '"' | '\\' | '\0') && !c.is_whitespace()).collect()
}

/// Did `root` start this shell command after `since`? Claude Code has no event for
/// "the user approved", but the approved command then runs as its child process.
pub fn command_started(root: u32, command: &str, since: f64) -> bool {
    let command = plain(command);
    command.len() >= 4 && all().iter().filter(|p| p.started >= since && p.pid != root).any(|p| {
        fs::read(format!("/proc/{}/cmdline", p.pid)).is_ok_and(|c| plain(&String::from_utf8_lossy(&c)).contains(&command))
            && ancestors(p.pid).iter().any(|a| a.pid == root)
    })
}
