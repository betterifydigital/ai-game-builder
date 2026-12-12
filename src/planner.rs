// Planner AI settings (Claude Code or Codex) plus install, login and test helpers.
use crate::config::home_dir;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize, Clone)]
pub struct PlannerSettings {
    pub provider: String, // "claude", "codex" or "off"
    pub batch: u32,
    pub max_per_day: u32,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        PlannerSettings { provider: "claude".to_string(), batch: 40, max_per_day: 10 }
    }
}

fn settings_path() -> PathBuf {
    home_dir().join("planner.json")
}

pub fn load() -> PlannerSettings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(s: &PlannerSettings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(settings_path(), text).map_err(|e| e.to_string())
}

fn exe_name(provider: &str) -> &'static str {
    if provider == "codex" {
        "codex"
    } else {
        "claude"
    }
}

pub fn is_installed(provider: &str) -> bool {
    crate::pathenv::refresh();
    if provider == "off" {
        return true;
    }
    let mut cmd = Command::new("where.exe");
    cmd.arg(exe_name(provider)).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

// First line of "<tool> --version", or None when it cannot run.
pub fn version(provider: &str) -> Option<String> {
    crate::pathenv::refresh();
    if provider == "off" {
        return None;
    }
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", exe_name(provider), "--version"]).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

// Asks the CLI itself whether it is logged in, without using any AI quota.
// Some(true/false) when the CLI answers clearly, None when it does not know.
pub fn login_status(provider: &str) -> Option<bool> {
    crate::pathenv::refresh();
    if provider == "off" {
        return None;
    }
    let mut cmd = Command::new("cmd");
    if provider == "codex" {
        cmd.args(["/C", "codex", "login", "status"]);
    } else {
        cmd.args(["/C", "claude", "auth", "status"]);
    }
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .to_lowercase();
    if text.contains("\"loggedin\": true") || text.contains("\"loggedin\":true") || text.contains("logged in using") {
        return Some(true);
    }
    if text.contains("\"loggedin\": false") || text.contains("not logged in") || text.contains("/login") {
        return Some(false);
    }
    if out.status.success() && !text.trim().is_empty() && provider == "codex" {
        return Some(true);
    }
    None
}

// What the planner script did last, read from refill.log: (ok, plain words).
pub fn last_run(log: &str) -> Option<(bool, String)> {
    for line in log.lines().rev() {
        let low = line.to_lowercase();
        let when = line.get(..19).unwrap_or("").replace('T', " ");
        if low.contains(" added ") && low.contains("tasks") {
            return Some((true, format!("{when}  planner added tasks")));
        }
        if low.contains("failed") {
            let why = if low.contains("authenticate") || low.contains("login") || low.contains("expired") {
                "not logged in, press Log in"
            } else {
                "AI call failed, see Log tab"
            };
            return Some((false, format!("{when}  {why}")));
        }
        if low.contains("no valid tasks") {
            return Some((false, format!("{when}  AI answered but no usable tasks")));
        }
        if low.contains("asking") {
            return Some((true, format!("{when}  waiting for the AI to answer")));
        }
    }
    None
}

// Opens a visible PowerShell window that runs the given script text.
fn run_visible(script: &str) -> Result<(), String> {
    let file = home_dir().join("_planner_task.ps1");
    std::fs::write(&file, script).map_err(|e| e.to_string())?;
    Command::new("cmd")
        .args(["/C", "start", "", "powershell.exe", "-NoExit", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&file)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_install(provider: &str) -> Result<(), String> {
    let script = if provider == "codex" {
        "Write-Host 'Installing Codex CLI (needs Node.js)...'\r\n\
         if (-not (Get-Command npm -ErrorAction SilentlyContinue)) { winget install OpenJS.NodeJS.LTS; Write-Host 'Node.js installed. Close this window, open the app again and press Install once more.'; return }\r\n\
         npm i -g @openai/codex\r\n\
         Write-Host 'Done. Close this window and press Log in.'\r\n"
    } else {
        "Write-Host 'Installing Claude Code...'\r\n\
         irm https://claude.ai/install.ps1 | iex\r\n\
         Write-Host 'Done. Close this window, open a new one is not needed: press Log in in the app.'\r\n"
    };
    run_visible(script)
}

pub fn open_login(provider: &str) -> Result<(), String> {
    let script = if provider == "codex" {
        "Write-Host 'Follow the steps to log in with your ChatGPT account.'\r\ncodex login\r\nWrite-Host 'Finished. Close this window and press Test connection.'\r\n"
    } else {
        "Write-Host 'Claude Code opens next. Type /login, finish in your browser, wait for the confirmation, then type /exit.'\r\nclaude\r\nWrite-Host 'Finished. Close this window and press Test connection.'\r\n"
    };
    run_visible(script)
}

fn has_word_ok(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric())
        .any(|w| w.eq_ignore_ascii_case("ok"))
}

// Sends a tiny prompt and reports in plain words whether the AI answered.
pub fn test_connection(provider: &str) -> (bool, String) {
    crate::pathenv::refresh();
    if provider == "off" {
        return (true, "Planner is off, nothing to test.".to_string());
    }
    let tmp = std::env::temp_dir().join("agb_planner_test.txt");
    let Ok(out) = File::create(&tmp) else {
        return (false, "Could not create a temp file.".to_string());
    };
    let Ok(err) = out.try_clone() else {
        return (false, "Could not create a temp file.".to_string());
    };
    let mut cmd = Command::new("cmd");
    if provider == "codex" {
        cmd.args(["/C", "codex", "exec", "--sandbox", "read-only", "-"]);
    } else {
        cmd.args(["/C", "claude", "-p"]);
    }
    cmd.stdin(Stdio::piped()).stdout(out).stderr(err);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (false, format!("Could not start: {e}")),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"Reply with exactly one word: OK\n");
    }
    let started = Instant::now();
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(150) {
                    let _ = child.kill();
                    return (false, "Timed out after 150 seconds.".to_string());
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => return (false, format!("Wait failed: {e}")),
        }
    };
    let text = String::from_utf8_lossy(&std::fs::read(&tmp).unwrap_or_default()).to_string();
    let lower = text.to_lowercase();
    if success && has_word_ok(&text) {
        return (true, "Connected: the AI answered OK.".to_string());
    }
    if lower.contains("not recognized") || lower.contains("not found") {
        return (false, "Not installed yet. Press Install.".to_string());
    }
    for hint in ["authenticate", "log in", "login", "expired", "unauthorized", "401", "sign in"] {
        if lower.contains(hint) {
            return (false, "Not logged in (or the login expired). Press Log in.".to_string());
        }
    }
    let short: String = text.trim().chars().take(300).collect();
    (false, format!("No valid answer. Output: {short}"))
}

#[cfg(test)]
mod tests {
    use super::{has_word_ok, last_run};

    #[test]
    fn last_run_reads_log() {
        let (ok, t) = last_run("2026-12-11T19:31:00 claude failed, code 1 : Failed to authenticate").unwrap();
        assert!(!ok && t.contains("Log in"));
        let (ok, _) = last_run("2026-12-11T19:31:00 added 40 tasks").unwrap();
        assert!(ok);
    }

    #[test]
    fn ok_is_a_whole_word() {
        assert!(has_word_ok("OK"));
        assert!(has_word_ok("\nok.\n"));
        assert!(!has_word_ok("invalid token"));
    }
}
