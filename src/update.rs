// Self-update from the public GitHub repo: version.txt says the newest build
// number, AI-Game-Builder.exe is the newest exe. Uses curl.exe (part of Windows).
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

// Build number of this exe. Raise it for every release (and in version.txt).
pub const VERSION: u32 = 38;

const BASE: &str = "https://raw.githubusercontent.com/betterifydigital/ai-game-builder/main";

pub fn curl() -> Command {
    let mut cmd = Command::new("curl.exe");
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd
}

pub fn latest_version() -> Option<u32> {
    let out = curl()
        .args(["-sfL", "--max-time", "20", &format!("{BASE}/version.txt")])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

fn sibling(exe: &PathBuf, ext: &str) -> PathBuf {
    exe.with_extension(ext)
}

// Remove the previous exe left behind by an update.
pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(sibling(&exe, "old"));
    }
}

// Download the newest exe, swap it in place and start it. The caller then exits.
pub fn download_and_swap() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new = sibling(&exe, "new");
    let old = sibling(&exe, "old");
    let _ = std::fs::remove_file(&new);
    let status = curl()
        .args(["-sfL", "--max-time", "300", "-o"])
        .arg(&new)
        .arg(format!("{BASE}/AI-Game-Builder.exe"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("curl failed: {e}"))?;
    if !status.success() {
        return Err("download failed (no internet, or the file is not published yet)".to_string());
    }
    let bytes = std::fs::read(&new).map_err(|e| e.to_string())?;
    if bytes.len() < 5_000_000 || &bytes[..2] != b"MZ" {
        let _ = std::fs::remove_file(&new);
        return Err("downloaded file is not a valid program".to_string());
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("cannot move current exe: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("cannot place new exe: {e}"));
    }
    Command::new(&exe).spawn().map_err(|e| e.to_string())?;
    Ok(())
}
