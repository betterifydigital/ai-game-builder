// "Fix with Claude": stops the loop after its current task, lets Claude Haiku repair the blocked
// tasks (fixer.ps1), then starts the loop again. Status is read from LocalAI\fixer_<game>.json.
use crate::config::home_dir;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

fn status_path(game: &str) -> std::path::PathBuf {
    home_dir().join(format!("fixer_{}.json", crate::agents::key(game)))
}

fn write_status(game: &str, state: &str, text: &str) {
    let v = serde_json::json!({ "state": state, "text": text });
    let _ = std::fs::write(status_path(game), v.to_string());
}

// One line for the screen, or empty when there is nothing to say.
pub fn status_text(game: &str) -> String {
    let Ok(t) = std::fs::read_to_string(status_path(game)) else { return String::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')) else { return String::new() };
    let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
    let ok = v.get("ok").and_then(|x| x.as_u64());
    let total = v.get("total").and_then(|x| x.as_u64());
    match (ok, total) {
        (Some(o), Some(t)) if t > 0 => format!("{text} ({o} fixed so far)"),
        _ => text.to_string(),
    }
}

fn loop_running(game: &str) -> bool {
    let want = game.replace('/', "\\").trim_end_matches('\\').to_lowercase().replace('\'', "''");
    let script = format!(
        "if (Get-CimInstance Win32_Process | Where-Object {{ $_.CommandLine -match 'loop\\.ps1' -and $_.CommandLine.ToLower().Contains('{want}') }}) {{ 'yes' }} else {{ 'no' }}"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).contains("yes")).unwrap_or(false)
}

pub fn start(game: &str) -> Result<(), String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("Claude is already fixing tasks".to_string());
    }
    let game = game.to_string();
    std::thread::spawn(move || {
        crate::pathenv::refresh();
        write_status(&game, "waiting", "Waiting for the loop to finish its current task");
        let _ = crate::procs::request_stop(&game);
        let mut waited = 0;
        while loop_running(&game) && waited < 40 {
            std::thread::sleep(Duration::from_secs(30));
            waited += 1;
        }
        if loop_running(&game) {
            write_status(&game, "error", "The loop did not stop in 20 minutes, so Claude did not start. Try again later.");
        } else {
            write_status(&game, "working", "Claude is starting");
            let script = home_dir().join("fixer.ps1");
            let mut cmd = Command::new("powershell.exe");
            cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(&script)
                .args(["-Project", &game])
                .current_dir(Path::new(&game))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            if cmd.status().is_err() {
                write_status(&game, "error", "Could not start fixer.ps1");
            }
        }
        let _ = crate::procs::start_loop(&game);
        RUNNING.store(false, Ordering::SeqCst);
    });
    Ok(())
}
