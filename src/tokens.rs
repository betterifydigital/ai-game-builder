// Token counts: the local model (read from the "Tokens: 4.2k sent, 312 received." lines Aider
// writes in loop.log, counted once each) and Claude Haiku (written by fixer.ps1 to claude_usage_<game>.json).
use crate::config::home_dir;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct LocalState {
    offset: u64,
    day: String,
    today_in: u64,
    today_out: u64,
    total_in: u64,
    total_out: u64,
    seen: bool, // false until the first full read of the log
}

#[derive(Default, Clone, Copy)]
pub struct Totals {
    pub today_in: u64,
    pub today_out: u64,
    pub total_in: u64,
    pub total_out: u64,
}

#[derive(Default, Clone, Copy)]
pub struct ClaudeTotals {
    pub today_in: u64,
    pub today_out: u64,
    pub total_in: u64,
    pub total_out: u64,
    pub total_cost: f64,
    pub runs: u64,
}

fn today() -> String {
    // Days since 1970 is enough to tell days apart.
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Curacao is UTC-4.
    ((secs as i64 - 4 * 3600) / 86400).to_string()
}

// Today as yyyy-MM-dd in Curacao time, the way the PowerShell scripts write "day" in claude_usage.
fn today_ymd() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = crate::stats::civil_from_days((secs as i64 - 4 * 3600).div_euclid(86400));
    format!("{y:04}-{m:02}-{d:02}")
}

// "4.2k" -> 4200, "1,234" -> 1234, "1.5M" -> 1500000.
pub fn parse_count(s: &str) -> Option<u64> {
    let t = s.trim().replace(',', "");
    let (num, mult) = if let Some(n) = t.strip_suffix(['k', 'K']) {
        (n, 1_000.0)
    } else if let Some(n) = t.strip_suffix(['m', 'M']) {
        (n, 1_000_000.0)
    } else {
        (t.as_str(), 1.0)
    };
    num.parse::<f64>().ok().map(|v| (v * mult).round() as u64)
}

// (sent, received) from one log line, if it is an Aider token line.
pub fn parse_line(l: &str) -> Option<(u64, u64)> {
    let i = l.find("Tokens: ")?;
    let rest = &l[i + 8..];
    let sent_at = rest.find(" sent")?;
    let sent = parse_count(&rest[..sent_at])?;
    let after = &rest[sent_at + 5..];
    let after = after.trim_start_matches([',', ' ']);
    let recv_at = after.find(" received")?;
    let recv = parse_count(&after[..recv_at])?;
    Some((sent, recv))
}

fn state_path(game: &str) -> std::path::PathBuf {
    home_dir().join(format!("tokens_{}.json", crate::agents::key(game)))
}

// Reads only the new part of loop.log since the last call. Cheap enough to call every few seconds.
pub fn local(game: &str) -> Totals {
    let sp = state_path(game);
    let mut st: LocalState = std::fs::read_to_string(&sp)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    let day = today();
    if st.day != day {
        st.day = day;
        st.today_in = 0;
        st.today_out = 0;
    }
    let log = Path::new(game).join("loop.log");
    if let Ok(mut f) = std::fs::File::open(&log) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < st.offset {
            st.offset = 0; // the log was started again
        }
        if len > st.offset && f.seek(SeekFrom::Start(st.offset)).is_ok() {
            let mut buf = Vec::new();
            let _ = f.by_ref().take(30_000_000).read_to_end(&mut buf);
            buf.retain(|b| *b != 0);
            // Only count up to the last complete line.
            let end = buf.iter().rposition(|b| *b == b'\n').map(|p| p + 1).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..end]).to_string();
            let (mut a, mut b) = (0u64, 0u64);
            for l in text.lines() {
                if let Some((s, r)) = parse_line(l) {
                    a += s;
                    b += r;
                }
            }
            st.total_in += a;
            st.total_out += b;
            if st.seen {
                st.today_in += a;
                st.today_out += b;
                if a + b > 0 {
                    add_local_row(game, &current_task(game), &local_model(game), a, b);
                }
            }
            st.offset += end as u64;
            st.seen = true;
            if let Ok(t) = serde_json::to_string(&st) {
                let _ = std::fs::write(&sp, t);
            }
        }
    }
    Totals { today_in: st.today_in, today_out: st.today_out, total_in: st.total_in, total_out: st.total_out }
}

pub fn claude(game: &str) -> ClaudeTotals {
    let f = home_dir().join(format!("claude_usage_{}.json", crate::agents::key(game)));
    let Ok(t) = std::fs::read_to_string(f) else { return ClaudeTotals::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')) else { return ClaudeTotals::default() };
    let n = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let same_day = v.get("day").and_then(|x| x.as_str()).map(|d| d == today_ymd()).unwrap_or(false);
    ClaudeTotals {
        today_in: if same_day { n("today_in") } else { 0 },
        today_out: if same_day { n("today_out") } else { 0 },
        total_in: n("total_in"),
        total_out: n("total_out"),
        total_cost: v.get("total_cost").and_then(|x| x.as_f64()).unwrap_or(0.0),
        runs: n("runs"),
    }
}

pub fn fmt(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}


#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Row {
    pub task: String,
    pub model: String,
    pub tin: u64,
    pub tout: u64,
    pub cost: f64,
    pub ts: u64,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn read_rows(f: &Path) -> Vec<Row> {
    let Ok(t) = std::fs::read_to_string(f) else { return Vec::new() };
    let t = t.trim_start_matches('\u{feff}');
    // PowerShell writes a single item as an object, several as an array.
    match serde_json::from_str::<serde_json::Value>(t) {
        Ok(serde_json::Value::Array(a)) => a.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect(),
        Ok(v @ serde_json::Value::Object(_)) => serde_json::from_value(v).ok().into_iter().collect(),
        _ => Vec::new(),
    }
}

// The task the loop is working on: the first open task in TASKS.md, without its FILES list.
pub fn current_task(game: &str) -> String {
    let text = std::fs::read_to_string(Path::new(game).join("TASKS.md")).unwrap_or_default();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("- [ ] ") {
            let t = rest.split(" FILES:").next().unwrap_or(rest).trim();
            return t.chars().take(160).collect();
        }
    }
    "(no open task)".to_string()
}

// The model the loop uses, from ollama_chat/<name> in loop.ps1.
pub fn local_model(game: &str) -> String {
    let text = std::fs::read_to_string(Path::new(game).join("loop.ps1")).unwrap_or_default();
    if let Some(i) = text.find("ollama_chat/") {
        let rest = &text[i + 12..];
        let name: String = rest.chars().take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'').collect();
        if !name.is_empty() {
            return name;
        }
    }
    "local model".to_string()
}

fn local_rows_path(game: &str) -> std::path::PathBuf {
    home_dir().join(format!("tokens_tasks_{}.json", crate::agents::key(game)))
}

fn add_local_row(game: &str, task: &str, model: &str, tin: u64, tout: u64) {
    let f = local_rows_path(game);
    let mut rows = read_rows(&f);
    if let Some(r) = rows.iter_mut().find(|r| r.task == task && r.model == model) {
        r.tin += tin;
        r.tout += tout;
        r.ts = now_secs();
    } else {
        rows.push(Row { task: task.to_string(), model: model.to_string(), tin, tout, cost: 0.0, ts: now_secs() });
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.ts));
    rows.truncate(300);
    if let Ok(t) = serde_json::to_string(&rows) {
        let _ = std::fs::write(f, t);
    }
}

// Rows of both models (local and Claude), newest first.
pub fn rows(game: &str, limit: usize) -> Vec<Row> {
    let mut all = read_rows(&local_rows_path(game));
    all.extend(read_rows(&home_dir().join(format!("claude_tasks_{}.json", crate::agents::key(game)))));
    all.sort_by_key(|r| std::cmp::Reverse(r.ts));
    all.truncate(limit);
    all
}

// Keeps the per task counts current even when the Performance tab is closed.
pub fn spawn_tracker() {
    std::thread::spawn(|| loop {
        for g in crate::config::load().games {
            let _ = local(&g.path);
        }
        std::thread::sleep(std::time::Duration::from_secs(15));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_aider_lines() {
        assert_eq!(parse_line("Tokens: 4.2k sent, 312 received."), Some((4200, 312)));
        assert_eq!(parse_line("Tokens: 12,345 sent, 1.5k received. Cost: $0.00"), Some((12345, 1500)));
        assert_eq!(parse_line("Applied edit to x.gd"), None);
    }
}
