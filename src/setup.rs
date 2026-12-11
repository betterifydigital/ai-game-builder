// Checks that a game folder has what the loop needs, and copies setup files
// from an already working game.
use std::path::Path;
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub fn missing(path: &str) -> Vec<&'static str> {
    let dir = Path::new(path);
    let mut out = Vec::new();
    if !dir.exists() {
        out.push("game folder does not exist");
        return out;
    }
    for (name, label) in [
        ("loop.ps1", "loop.ps1 (the AI loop)"),
        ("HANDOFF.md", "HANDOFF.md (rules for the AI)"),
        ("TASKS.md", "TASKS.md (task list)"),
        (".gitignore", ".gitignore"),
        (".git", "git repository (git init, then a first commit)"),
    ] {
        if !dir.join(name).exists() {
            out.push(label);
        }
    }
    out
}

pub fn install_from(path: &str, source: &str) -> Result<Vec<String>, String> {
    let dir = Path::new(path);
    let src = Path::new(source);
    if !dir.exists() {
        return Err("game folder does not exist".to_string());
    }
    let mut done = Vec::new();
    for name in ["loop.ps1", "HANDOFF.md"] {
        if !dir.join(name).exists() && src.join(name).exists() {
            std::fs::copy(src.join(name), dir.join(name)).map_err(|e| e.to_string())?;
            done.push(format!("copied {name}"));
        }
    }
    if !dir.join("TASKS.md").exists() {
        std::fs::write(dir.join("TASKS.md"), "# Tasks\n").map_err(|e| e.to_string())?;
        done.push("created TASKS.md".to_string());
    }
    if !dir.join(".gitignore").exists() {
        let text = ".godot/\nloop.log\nSTOP\n.aider*\n*.tmp\n__pycache__/\n";
        std::fs::write(dir.join(".gitignore"), text).map_err(|e| e.to_string())?;
        done.push("created .gitignore".to_string());
    }
    if !dir.join(".git").exists() {
        let mut cmd = Command::new("git");
        cmd.arg("init").current_dir(dir).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        cmd.status().map_err(|e| e.to_string())?;
        done.push("ran git init".to_string());
    }
    Ok(done)
}
