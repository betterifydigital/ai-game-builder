// Samples memory and GPU use every 10 s while an AI loop runs, and keeps them in metrics.csv
// next to the app so the Performance tab can match them to each task.
use crate::config::home_dir;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub ts: i64,
    pub ram_used: i64,   // MB
    pub ram_total: i64,  // MB
    pub ollama: i64,     // MB used by ollama processes
    pub gpu: i64,        // percent, -1 when no NVIDIA GPU
    pub vram: i64,       // MB, -1 when unknown
    pub vram_total: i64, // MB, -1 when unknown
}

pub fn file() -> PathBuf {
    home_dir().join("metrics.csv")
}

fn out(prog: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(prog);
    cmd.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let o = cmd.output().ok()?;
    if !o.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&o.stdout).to_string())
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn nums(text: &str) -> Vec<i64> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|p| p.trim().parse::<i64>().ok())
        .collect()
}

pub fn sample() -> Option<Sample> {
    let ps = "$o=Get-CimInstance Win32_OperatingSystem; $p=(Get-Process ollama* -ErrorAction SilentlyContinue | Measure-Object WorkingSet64 -Sum).Sum; '{0},{1},{2}' -f [int](($o.TotalVisibleMemorySize-$o.FreePhysicalMemory)/1024),[int]($o.TotalVisibleMemorySize/1024),[int]($p/1MB)";
    let mem = nums(&out("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", ps])?);
    if mem.len() < 3 {
        return None;
    }
    let gpu = out(
        "nvidia-smi",
        &["--query-gpu=utilization.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"],
    )
    .map(|t| nums(&t))
    .filter(|v| v.len() >= 3);
    let (g, v, vt) = match gpu {
        Some(v) => (v[0], v[1], v[2]),
        None => (-1, -1, -1),
    };
    Some(Sample { ts: now(), ram_used: mem[0], ram_total: mem[1], ollama: mem[2], gpu: g, vram: v, vram_total: vt })
}

fn line(s: &Sample) -> String {
    format!("{},{},{},{},{},{},{}\n", s.ts, s.ram_used, s.ram_total, s.ollama, s.gpu, s.vram, s.vram_total)
}

pub fn parse_line(l: &str) -> Option<Sample> {
    let v: Vec<i64> = l.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    if v.len() < 7 {
        return None;
    }
    Some(Sample { ts: v[0], ram_used: v[1], ram_total: v[2], ollama: v[3], gpu: v[4], vram: v[5], vram_total: v[6] })
}

pub fn read_all() -> Vec<Sample> {
    std::fs::read_to_string(file()).unwrap_or_default().lines().filter_map(parse_line).collect()
}

// Keeps five days of samples, then samples every 10 s while any loop.ps1 is running.
pub fn spawn_sampler(latest: Arc<Mutex<Option<Sample>>>, procs: Arc<Mutex<Vec<String>>>) {
    std::thread::spawn(move || {
        let keep_from = now() - 5 * 86400;
        let kept: String = read_all().iter().filter(|s| s.ts >= keep_from).map(line).collect();
        let _ = std::fs::write(file(), kept);
        loop {
            let running = procs.lock().map(|l| l.iter().any(|x| x.contains("loop.ps1"))).unwrap_or(false);
            if running {
                if let Some(s) = sample() {
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file()) {
                        let _ = f.write_all(line(&s).as_bytes());
                    }
                    if let Ok(mut g) = latest.lock() {
                        *g = Some(s);
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_round_trip() {
        let s = Sample { ts: 5, ram_used: 20000, ram_total: 32000, ollama: 9000, gpu: 80, vram: 5500, vram_total: 6144 };
        let back = parse_line(line(&s).trim()).unwrap();
        assert_eq!(back.vram, 5500);
        assert_eq!(nums("45, 5500, 6144\n"), vec![45, 5500, 6144]);
    }
}
