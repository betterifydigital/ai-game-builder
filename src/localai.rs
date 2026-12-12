// Checks and installers for the local coding AI stack (Git, Python, Ollama, model, Aider, Godot).
use crate::config::home_dir;
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const DEFAULT_MODEL: &str = "qwen3-coder:30b";

#[derive(Clone)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
    pub fix: Option<Fix>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Fix {
    Git,
    Python,
    Ollama,
    Model,
    Aider,
}

fn run(args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("cmd");
    cmd.arg("/C").args(args).stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

fn first_line(t: &str) -> String {
    t.lines().next().unwrap_or("").trim().to_string()
}

// The model a game's loop.ps1 uses (looks for ollama_chat/<model>), else the default.
pub fn model_for(project: &str) -> String {
    let text = std::fs::read_to_string(format!("{project}\\loop.ps1")).unwrap_or_default();
    parse_model(&text).unwrap_or_else(|| DEFAULT_MODEL.to_string())
}

fn parse_model(text: &str) -> Option<String> {
    let key = "ollama_chat/";
    let i = text.find(key)? + key.len();
    let m: String = text[i..]
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, ':' | '.' | '-' | '_'))
        .collect();
    if m.is_empty() { None } else { Some(m) }
}

pub const SUGGESTED: [(&str, &str); 12] = [
    ("qwen3-coder:30b", "best quality, 19 GB"),
    ("qwen2.5-coder:32b", "strong, 20 GB"),
    ("devstral:24b", "agent coding, 14 GB"),
    ("gpt-oss:20b", "general, 14 GB"),
    ("codestral:22b", "code, 13 GB"),
    ("qwen2.5-coder:14b", "balanced, 9 GB"),
    ("deepseek-coder-v2:16b", "code, 9 GB"),
    ("qwen3:14b", "general, 9 GB"),
    ("qwen2.5-coder:7b", "fast, 4.7 GB"),
    ("qwen3:8b", "fast general, 5 GB"),
    ("llama3.1:8b", "fast general, 4.9 GB"),
    ("qwen2.5-coder:3b", "tiny and quick, 1.9 GB"),
];

// Names of the models Ollama has downloaded (first column of `ollama list`).
pub fn installed_models() -> Vec<String> {
    crate::pathenv::refresh();
    run(&["ollama", "list"])
        .map(|t| {
            t.lines()
                .skip(1)
                .filter_map(|l| l.split_whitespace().next().map(|m| m.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

// Rewrites every ollama_chat/<model> in the game's loop.ps1 to the new model.
pub fn set_model(project: &str, model: &str) -> Result<(), String> {
    let model = model.trim();
    if model.is_empty() || model.contains(char::is_whitespace) {
        return Err("Type a model name like qwen2.5-coder:14b".to_string());
    }
    let path = format!("{project}\\loop.ps1");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Cannot read loop.ps1: {e}"))?;
    let new = replace_model(&text, model).ok_or("No model line found in loop.ps1")?;
    std::fs::write(&path, new).map_err(|e| e.to_string())
}

fn replace_model(text: &str, model: &str) -> Option<String> {
    let key = "ollama_chat/";
    let mut out = String::new();
    let mut rest = text;
    let mut found = false;
    while let Some(i) = rest.find(key) {
        found = true;
        let start = i + key.len();
        out.push_str(&rest[..start]);
        out.push_str(model);
        let tail = &rest[start..];
        let len: usize = tail
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, ':' | '.' | '-' | '_'))
            .map(|c| c.len_utf8())
            .sum();
        rest = &tail[len..];
    }
    out.push_str(rest);
    if found { Some(out) } else { None }
}

// Starts the Ollama server in the background if it is installed but not answering.
pub fn start_ollama() {
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", "ollama", "serve"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW | 0x0000_0200);
    let _ = cmd.spawn();
}

pub fn run_checks(model: &str) -> Vec<Check> {
    crate::pathenv::refresh();
    let mut v = Vec::new();
    let git = run(&["git", "--version"]);
    v.push(Check { name: "Git", ok: git.is_some(), detail: git.map(|t| first_line(&t)).unwrap_or("not found".into()), fix: Some(Fix::Git) });
    let py = run(&["python", "--version"]);
    v.push(Check { name: "Python", ok: py.is_some(), detail: py.map(|t| first_line(&t)).unwrap_or("not found".into()), fix: Some(Fix::Python) });
    let ol = run(&["ollama", "--version"]);
    let ol_ok = ol.is_some();
    v.push(Check { name: "Ollama installed", ok: ol_ok, detail: ol.map(|t| first_line(&t)).unwrap_or("not found".into()), fix: Some(Fix::Ollama) });
    let mut list = if ol_ok { run(&["ollama", "list"]) } else { None };
    if ol_ok && list.is_none() {
        start_ollama();
        std::thread::sleep(std::time::Duration::from_secs(4));
        list = run(&["ollama", "list"]);
    }
    v.push(Check {
        name: "Ollama running",
        ok: list.is_some(),
        detail: if list.is_some() { "answering".into() } else if ol_ok { "could not start, open the Ollama app".into() } else { "install Ollama first".into() },
        fix: None,
    });
    let has_model = list.as_ref().map(|l| l.to_lowercase().contains(&model.to_lowercase())).unwrap_or(false);
    v.push(Check {
        name: "Model",
        ok: has_model,
        detail: if has_model { model.to_string() } else { format!("{model} not downloaded (about 18 GB)") },
        fix: if list.is_some() { Some(Fix::Model) } else { None },
    });
    let ai = run(&["aider", "--version"]);
    v.push(Check { name: "Aider", ok: ai.is_some(), detail: ai.map(|t| first_line(&t)).unwrap_or("not found".into()), fix: Some(Fix::Aider) });
    let gd = run(&["godot", "--version"]);
    v.push(Check { name: "Godot", ok: gd.is_some(), detail: gd.map(|t| first_line(&t)).unwrap_or("not on PATH (put godot.exe folder on PATH)".into()), fix: None });
    v
}

fn run_visible(script: &str) -> Result<(), String> {
    let file = home_dir().join("_localai_task.ps1");
    std::fs::write(&file, script).map_err(|e| e.to_string())?;
    Command::new("cmd")
        .args(["/C", "start", "", "powershell.exe", "-NoExit", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&file)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// One visible window that installs everything that is missing, in order, then pulls the model.
pub fn install_all(missing: &[Fix], model: &str) -> Result<(), String> {
    let mut s = String::from("$ErrorActionPreference = 'Continue'\r\n");
    for f in [Fix::Git, Fix::Python, Fix::Ollama, Fix::Aider] {
        if !missing.contains(&f) {
            continue;
        }
        s.push_str(match f {
            Fix::Git => "Write-Host '== Git =='; winget install --id Git.Git -e\r\n",
            Fix::Python => "Write-Host '== Python =='; winget install --id Python.Python.3.12 -e\r\n",
            Fix::Ollama => "Write-Host '== Ollama =='; winget install --id Ollama.Ollama -e\r\n",
            _ => "Write-Host '== Aider =='; python -m pip install --upgrade aider-chat\r\n",
        });
    }
    if missing.contains(&Fix::Model) || missing.contains(&Fix::Ollama) {
        s.push_str(&format!(
            "Write-Host '== Model {model} (large download) =='\r\n$env:Path = [Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [Environment]::GetEnvironmentVariable('Path','User')\r\nStart-Sleep 5\r\nStart-Process ollama -ArgumentList 'serve' -WindowStyle Hidden\r\nStart-Sleep 6\r\nollama pull {model}\r\n"
        ));
    }
    s.push_str("Write-Host 'Finished. Close this window, press Re-check (no restart needed).'\r\n");
    run_visible(&s)
}

pub fn install(fix: Fix, model: &str) -> Result<(), String> {
    let s = match fix {
        Fix::Git => "winget install --id Git.Git -e\r\nWrite-Host 'Done. Close this window and press Re-check.'\r\n".to_string(),
        Fix::Python => "winget install --id Python.Python.3.12 -e\r\nWrite-Host 'Done. Close this window, the app re-checks by itself.'\r\n".to_string(),
        Fix::Ollama => "winget install --id Ollama.Ollama -e\r\nWrite-Host 'Done. Open the Ollama app once, close this window, press Re-check.'\r\n".to_string(),
        Fix::Model => format!("Write-Host 'Downloading {model}, this is large and can take a while...'\r\nollama pull {model}\r\nWrite-Host 'Done. Close this window and press Re-check.'\r\n"),
        Fix::Aider => "python -m pip install --upgrade aider-chat\r\nWrite-Host 'Done. Close this window, the app re-checks by itself.'\r\n".to_string(),
    };
    run_visible(&s)
}

#[cfg(test)]
mod tests {
    use super::{parse_model, replace_model};
    #[test]
    fn replaces_every_model() {
        let t = "a ollama_chat/old:1b b ollama_chat/old:1b";
        assert_eq!(replace_model(t, "new:2b").unwrap(), "a ollama_chat/new:2b b ollama_chat/new:2b");
        assert!(replace_model("none", "x").is_none());
    }
    #[test]
    fn finds_model_in_loop_script() {
        let t = "aider --model ollama_chat/qwen3-coder:30b --yes";
        assert_eq!(parse_model(t).as_deref(), Some("qwen3-coder:30b"));
        assert!(parse_model("nothing").is_none());
    }
}
