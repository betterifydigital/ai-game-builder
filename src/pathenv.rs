// Windows only hands a program its PATH at launch. After an install window adds Git, Python or
// Ollama, this re-reads PATH from the registry so the running app sees the new tools.
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub fn refresh() {
    if let Ok(mut last) = LAST.lock() {
        if last.map(|t| t.elapsed() < Duration::from_secs(5)).unwrap_or(false) {
            return;
        }
        *last = Some(Instant::now());
    }
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "[Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [Environment]::GetEnvironmentVariable('Path','User')",
    ])
    .stdin(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let Ok(out) = cmd.output() else { return };
    let fresh = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if fresh.len() < 10 {
        return;
    }
    let old = std::env::var("PATH").unwrap_or_default();
    let merged = merge(&fresh, &old);
    // Single-threaded callers only: set_var is called from background check threads one at a time.
    unsafe { std::env::set_var("PATH", merged) };
}

// Fresh entries first, then anything the old PATH had that the fresh one lacks.
fn merge(fresh: &str, old: &str) -> String {
    let mut parts: Vec<String> = fresh.split(';').filter(|p| !p.is_empty()).map(|p| p.to_string()).collect();
    for p in old.split(';').filter(|p| !p.is_empty()) {
        if !parts.iter().any(|q| q.eq_ignore_ascii_case(p)) {
            parts.push(p.to_string());
        }
    }
    parts.join(";")
}

#[cfg(test)]
mod tests {
    use super::merge;
    #[test]
    fn merge_keeps_both_without_duplicates() {
        assert_eq!(merge("C:\\a;C:\\b", "c:\\B;C:\\c"), "C:\\a;C:\\b;C:\\c");
    }
}
