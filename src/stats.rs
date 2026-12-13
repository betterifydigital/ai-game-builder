// Performance numbers for one game, worked out from its git history (AI commits).
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Clone)]
pub struct TaskRow {
    pub subject: String,
    pub date: String,
    pub ok: bool,
    pub minutes: Option<f32>,
    pub ram_avg_gb: Option<f32>,
    pub gpu_avg: Option<f32>,
    pub vram_peak_gb: Option<f32>,
}

#[derive(Clone, Default)]
pub struct Stats {
    pub rows: Vec<TaskRow>, // newest first, last 15
    pub avg_ram_gb: Option<f32>,
    pub avg_gpu: Option<f32>,
    pub peak_vram_gb: Option<f32>,
    pub days: Vec<(String, u32, u32)>, // date, done, blocked (last 14 days, oldest first)
    pub done_today: u32,
    pub done_7: u32,
    pub blocked_7: u32,
    pub success_pct: Option<f32>, // last 30 days
    pub avg_min: Option<f32>,
    pub total_done: u32,
    pub first_date: String,
}

struct Entry {
    ts: i64,
    date: String,
    done: bool,
    blocked: bool,
    subject: String,
}

fn parse(text: &str) -> Vec<Entry> {
    let mut v = Vec::new();
    for line in text.lines() {
        let mut p = line.splitn(3, '\t');
        let (Some(ts), Some(date), Some(subject)) = (p.next(), p.next(), p.next()) else { continue };
        let Ok(ts) = ts.trim().parse::<i64>() else { continue };
        let blocked = subject.starts_with("AI blocked");
        let done = subject.starts_with("AI:") && !blocked;
        if done || blocked {
            v.push(Entry { ts, date: date.trim().to_string(), done, blocked, subject: subject.to_string() });
        }
    }
    v.sort_by_key(|e| e.ts);
    v
}

// Days since 1970-01-01 for a civil date, and back (Howard Hinnant's algorithms).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn day_number(date: &str) -> Option<i64> {
    let mut p = date.split('-');
    let y = p.next()?.parse().ok()?;
    let m = p.next()?.parse().ok()?;
    let d = p.next()?.parse().ok()?;
    Some(days_from_civil(y, m, d))
}

fn day_string(n: i64) -> String {
    let (y, m, d) = civil_from_days(n);
    format!("{y:04}-{m:02}-{d:02}")
}

fn compute(entries: &[Entry], today: &str, samples: &[crate::metrics::Sample]) -> Stats {
    let mut s = Stats::default();
    let Some(t) = day_number(today) else { return s };
    for back in (0..14).rev() {
        let date = day_string(t - back);
        let done = entries.iter().filter(|e| e.done && e.date == date).count() as u32;
        let blocked = entries.iter().filter(|e| e.blocked && e.date == date).count() as u32;
        s.days.push((date, done, blocked));
    }
    s.done_today = s.days.last().map(|d| d.1).unwrap_or(0);
    s.done_7 = s.days.iter().rev().take(7).map(|d| d.1).sum();
    s.blocked_7 = s.days.iter().rev().take(7).map(|d| d.2).sum();
    let (mut d30, mut b30) = (0u32, 0u32);
    for e in entries {
        if let Some(n) = day_number(&e.date) {
            if t - n < 30 {
                if e.done { d30 += 1 } else { b30 += 1 }
            }
        }
    }
    if d30 + b30 > 0 {
        s.success_pct = Some(d30 as f32 * 100.0 / (d30 + b30) as f32);
    }
    // Average time per task: gaps between consecutive AI commits that are under 2 hours.
    let gaps: Vec<i64> = entries.windows(2).map(|w| w[1].ts - w[0].ts).filter(|g| *g > 0 && *g < 7200).collect();
    if !gaps.is_empty() {
        s.avg_min = Some(gaps.iter().sum::<i64>() as f32 / gaps.len() as f32 / 60.0);
    }
    // Per task: time since the previous AI commit, and memory/GPU samples inside that window.
    let mut rows = Vec::new();
    let (mut ram_all, mut gpu_all, mut vram_peak) = (Vec::new(), Vec::new(), 0i64);
    for (i, e) in entries.iter().enumerate() {
        let prev_ts = if i > 0 { entries[i - 1].ts } else { e.ts };
        let gap = e.ts - prev_ts;
        let minutes = if i > 0 && gap > 0 && gap < 7200 { Some(gap as f32 / 60.0) } else { None };
        let win: Vec<&crate::metrics::Sample> =
            samples.iter().filter(|m| m.ts > prev_ts && m.ts <= e.ts && minutes.is_some()).collect();
        let avg = |f: &dyn Fn(&crate::metrics::Sample) -> i64| -> Option<f32> {
            let v: Vec<i64> = win.iter().map(|m| f(m)).filter(|x| *x >= 0).collect();
            if v.is_empty() { None } else { Some(v.iter().sum::<i64>() as f32 / v.len() as f32) }
        };
        let ram = avg(&|m| m.ram_used).map(|x| x / 1024.0);
        let gpu = avg(&|m| m.gpu);
        let vp = win.iter().map(|m| m.vram).max().filter(|x| *x >= 0);
        if let Some(r) = ram { ram_all.push(r) }
        if let Some(g) = gpu { gpu_all.push(g) }
        if let Some(v) = vp { vram_peak = vram_peak.max(v) }
        rows.push(TaskRow {
            subject: e.subject.trim_start_matches("AI blocked:").trim_start_matches("AI:").trim().to_string(),
            date: e.date.clone(),
            ok: e.done,
            minutes,
            ram_avg_gb: ram,
            gpu_avg: gpu,
            vram_peak_gb: vp.map(|v| v as f32 / 1024.0),
        });
    }
    if !ram_all.is_empty() { s.avg_ram_gb = Some(ram_all.iter().sum::<f32>() / ram_all.len() as f32) }
    if !gpu_all.is_empty() { s.avg_gpu = Some(gpu_all.iter().sum::<f32>() / gpu_all.len() as f32) }
    if vram_peak > 0 { s.peak_vram_gb = Some(vram_peak as f32 / 1024.0) }
    rows.reverse();
    rows.truncate(15);
    s.rows = rows;
    s.total_done = entries.iter().filter(|e| e.done).count() as u32;
    s.first_date = entries.first().map(|e| e.date.clone()).unwrap_or_default();
    s
}

fn run(dir: &str, prog: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(prog);
    cmd.args(args).current_dir(dir).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn load(project: &str) -> Option<Stats> {
    crate::pathenv::refresh();
    let log = run(
        project,
        "git",
        &["log", "--since=45.days", "--date=format:%Y-%m-%d", "--pretty=format:%ct%x09%cd%x09%s"],
    )?;
    let today = run(
        project,
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", "(Get-Date).ToString('yyyy-MM-dd')"],
    )?;
    Some(compute(&parse(&log), today.trim(), &crate::metrics::read_all()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_dates() {
        let text = "1000\t2026-12-10\tAI: a\n1600\t2026-12-10\tAI blocked: b\n2200\t2026-12-11\tAI: c\n9\t2026-12-11\tPlanner: 40 new tasks";
        let s = compute(&parse(text), "2026-12-11", &[]);
        assert_eq!(s.done_today, 1);
        assert_eq!(s.done_7, 2);
        assert_eq!(s.blocked_7, 1);
        assert_eq!(s.days.len(), 14);
        assert_eq!(s.days[0].0, "2026-11-28");
        assert!((s.avg_min.unwrap() - 10.0).abs() < 0.01);
        assert!((s.success_pct.unwrap() - 66.6).abs() < 0.2);
    }
}
