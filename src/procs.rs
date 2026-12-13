// Starts, stops and detects the hidden background scripts of a game
// (loop.ps1 in the game folder, refill.ps1 planner, panel.py phone page).
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub type Lines = Arc<Mutex<Vec<String>>>;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

const LIST_SCRIPT: &str = "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'loop\\.ps1|refill\\.ps1|reviewer\\.ps1|qa\\.ps1|panel\\.py' } | ForEach-Object { $_.CommandLine }";

// Background thread: every 5 s keep the lowercase command lines of our scripts.
pub fn spawn_poller(shared: Lines) {
    std::thread::spawn(move || loop {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", LIST_SCRIPT])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            let lines: Vec<String> = text
                .lines()
                .map(|l| l.trim().to_lowercase())
                .filter(|l| !l.is_empty())
                .collect();
            if let Ok(mut guard) = shared.lock() {
                *guard = lines;
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    });
}

// Watchdog: a Godot test started by the loop that runs far too long is stuck (a hung test
// blocks the loop for hours). Stop only godot processes that belong to a loop.ps1 tree and
// are older than 10 minutes. The loop then sees a failed check and carries on.
const WATCHDOG_SCRIPT: &str = r#"
$all = Get-CimInstance Win32_Process
$roots = @($all | Where-Object { $_.CommandLine -match 'loop\.ps1' } | ForEach-Object { $_.ProcessId })
if ($roots.Count -gt 0) {
  $set = @{}; foreach ($r in $roots) { $set[[int]$r] = $true }
  $changed = $true
  while ($changed) {
    $changed = $false
    foreach ($p in $all) { if ($set.ContainsKey([int]$p.ParentProcessId) -and -not $set.ContainsKey([int]$p.ProcessId)) { $set[[int]$p.ProcessId] = $true; $changed = $true } }
  }
  foreach ($p in $all) {
    if ($set.ContainsKey([int]$p.ProcessId) -and $p.Name -match '^godot' -and $p.CreationDate -lt (Get-Date).AddMinutes(-10)) {
      Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    }
  }
}
"#;

pub fn spawn_watchdog() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(60));
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", WATCHDOG_SCRIPT])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.status();
    });
}

pub fn is_running(lines: &[String], script: &str, path: &str) -> bool {
    let want = path.to_lowercase().replace('/', "\\");
    let want = want.trim_end_matches('\\').to_string();
    lines
        .iter()
        .any(|l| l.contains(script) && l.replace('/', "\\").contains(&want))
}

fn background(cmd: &mut Command) -> Result<(), String> {
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn stop_file_exists(path: &str) -> bool {
    Path::new(path).join("STOP").exists()
}

// Graceful stop: the loop finishes the current task, then exits.
pub fn request_stop(path: &str) -> Result<(), String> {
    std::fs::write(Path::new(path).join("STOP"), "").map_err(|e| e.to_string())
}

pub fn start_loop(path: &str) -> Result<(), String> {
    crate::pathenv::refresh();
    let dir = Path::new(path);
    // With the Claude builder the script comes from the app folder (claude_loop.ps1, found by its name
    // like loop.ps1); with the local builder it is the game's own loop.ps1.
    let claude = crate::roles::builder_is_claude();
    let script = if claude { crate::config::home_dir().join("claude_loop.ps1") } else { dir.join("loop.ps1") };
    if !script.exists() {
        return Err(if claude {
            "claude_loop.ps1 is missing in the LocalAI folder, restart the app".to_string()
        } else {
            "loop.ps1 is missing in this game folder (see the Setup tab)".to_string()
        });
    }
    let _ = std::fs::remove_file(dir.join("STOP"));
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-ExecutionPolicy", "Bypass", "-File"]).arg(&script);
    if claude {
        cmd.args(["-Project", path]);
    }
    cmd.current_dir(dir);
    background(&mut cmd)
}

// Safe restart of a stuck loop. Nothing in the game folder is changed or deleted:
// 1) a backup of the uncommitted changes is saved as a patch in LocalAI\\restart-backups,
// 2) only the loop.ps1 process of this game (and its children) is stopped,
// 3) the loop is started again; the unfinished task is still open, so it is retried.
pub fn restart_loop(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || {
        let dir = Path::new(&path);
        let backups = crate::config::home_dir().join("restart-backups");
        if std::fs::create_dir_all(&backups).is_ok() {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let mut git = Command::new("git");
            git.args(["diff", "HEAD"]).current_dir(dir).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
            #[cfg(windows)]
            git.creation_flags(CREATE_NO_WINDOW);
            if let Ok(out) = git.output() {
                if !out.stdout.is_empty() {
                    let _ = std::fs::write(backups.join(format!("{stamp}.patch")), &out.stdout);
                }
            }
        }
        let want = path.replace('/', "\\").trim_end_matches('\\').to_lowercase().replace('\'', "''");
        let script = format!(
            "Get-CimInstance Win32_Process | Where-Object {{ $_.CommandLine -match 'loop\\.ps1' -and $_.CommandLine.ToLower().Contains('{want}') -and $_.ProcessId -ne $PID }} | ForEach-Object {{ taskkill /PID $_.ProcessId /T /F | Out-Null }}"
        );
        let mut kill = Command::new("powershell.exe");
        kill.args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        kill.creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status();
        std::thread::sleep(Duration::from_secs(3));
        let _ = start_loop(&path);
    });
}

// Restarts Ollama (the model server) when it is broken, then restarts the loop of this game.
// Stops only processes named ollama*, starts `ollama serve` hidden again.
pub fn restart_ollama(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || {
        let mut kill = Command::new("powershell.exe");
        kill.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Process | Where-Object { $_.Name -match '^ollama' } | Stop-Process -Force -ErrorAction SilentlyContinue",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        kill.creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status();
        std::thread::sleep(Duration::from_secs(3));
        crate::pathenv::refresh();
        let mut serve = Command::new("ollama");
        serve.arg("serve");
        let _ = background(&mut serve);
        std::thread::sleep(Duration::from_secs(10));
        restart_loop(&path);
    });
}

pub fn start_planner(path: &str) -> Result<(), String> {
    start_script("refill.ps1", path)
}

// Starts one of the helper scripts that sit next to the exe (planner, reviewer, QA) for a game.
pub fn start_script(name: &str, path: &str) -> Result<(), String> {
    crate::pathenv::refresh();
    let home = crate::config::home_dir();
    let script = home.join(name);
    if !script.exists() {
        return Err(format!("{name} not found next to the exe"));
    }
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg(path)
        .current_dir(&home);
    background(&mut cmd)
}

// Stops every running refill.ps1 (not this helper) and starts the planner again.
pub fn restart_planner(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || {
        let mut kill = Command::new("powershell.exe");
        kill.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'refill\\.ps1' -and $_.ProcessId -ne $PID } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        kill.creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status();
        std::thread::sleep(Duration::from_secs(2));
        let _ = start_planner(&path);
    });
}

// Starts the reviewer and QA for a game when they are not running yet.
pub fn start_agents(lines: &[String], path: &str) -> Vec<String> {
    let mut notes = Vec::new();
    for (script, label) in [("reviewer.ps1", "reviewer"), ("qa.ps1", "QA")] {
        if is_running(lines, script, path) {
            continue;
        }
        match start_script(script, path) {
            Ok(()) => notes.push(format!("{label} started")),
            Err(e) => notes.push(format!("{label}: {e}")),
        }
    }
    notes
}

pub fn start_panel(path: &str) -> Result<(), String> {
    let home = crate::config::home_dir();
    if !home.join("panel.py").exists() {
        return Err("panel.py not found next to the exe".to_string());
    }
    let mut cmd = Command::new("python");
    cmd.arg("panel.py").arg(path).current_dir(&home);
    background(&mut cmd)
}

pub fn open_folder(path: &str) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

pub fn open_phone_page() {
    let home = crate::config::home_dir();
    if let Ok(key) = std::fs::read_to_string(home.join("panel.key")) {
        let url = format!("http://localhost:8765/?k={}", key.trim());
        let _ = Command::new("cmd").args(["/C", "start", "", &url]).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::is_running;

    #[test]
    fn matches_script_and_path() {
        let lines = vec![
            r#"powershell.exe -executionpolicy bypass -file c:\games\vianera\loop.ps1"#.to_string(),
            r#"powershell.exe -executionpolicy bypass -file c:\games\localai\refill.ps1 c:\games\vianera"#.to_string(),
        ];
        assert!(is_running(&lines, "loop.ps1", r"C:\Games\ViaNera"));
        assert!(is_running(&lines, "refill.ps1", "C:/Games/ViaNera/"));
        assert!(!is_running(&lines, "loop.ps1", r"C:\Games\CityBuilder"));
        assert!(!is_running(&lines, "panel.py", r"C:\Games\ViaNera"));
    }
}

// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", "start", "", url]);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let _ = cmd.spawn();
}

// Puts text on the Windows clipboard using the built-in clip.exe (egui's own clipboard is not built in).
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut cmd = Command::new("clip.exe");
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}
