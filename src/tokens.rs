// Token counts of the Claude team: the scripts (claude_loop.ps1, fixer.ps1, refill.ps1) write the totals
// to claude_usage_<game>.json and one row per task and model to claude_tasks_<game>.json.
use crate::config::home_dir;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Default, Clone, Copy)]
pub struct ClaudeTotals {
    pub today_in: u64,
    pub today_out: u64,
    pub total_in: u64,
    pub total_out: u64,
    pub total_cost: f64,
    pub runs: u64,
}

// Today as yyyy-MM-dd in Curacao time, the way the PowerShell scripts write "day" in claude_usage.
fn today_ymd() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = crate::stats::civil_from_days((secs as i64 - 4 * 3600).div_euclid(86400));
    format!("{y:04}-{m:02}-{d:02}")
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

// The newest rows (one per task and model), newest first.
pub fn rows(game: &str, limit: usize) -> Vec<Row> {
    let mut all = read_rows(&home_dir().join(format!("claude_tasks_{}.json", crate::agents::key(game))));
    all.sort_by_key(|r| std::cmp::Reverse(r.ts));
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_counts() {
        assert_eq!(fmt(999), "999");
        assert_eq!(fmt(4200), "4.2k");
        assert_eq!(fmt(1_500_000), "1.5M");
    }
}
