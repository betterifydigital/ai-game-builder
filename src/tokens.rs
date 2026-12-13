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
    let same_day = v.get("day").and_then(|x| x.as_str()).map(|d| d == today()).unwrap_or(false);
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
