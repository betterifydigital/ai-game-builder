// Who does which job: the builder does tasks, the escalation model takes over when the builder fails,
// the supervisor reviews and tests, the director plans. Saved as roles.json for the PowerShell scripts.
use crate::config::home_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MODELS: [&str; 3] = ["haiku", "sonnet", "opus"];

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Roles {
    pub builder: String, // "claude" (claude_loop.ps1) or "local" (the game's loop.ps1 with Ollama)
    pub builder_model: String,
    pub escalate_model: String,
    pub supervisor_model: String,
    pub director_model: String,
}

impl Default for Roles {
    fn default() -> Self {
        Roles {
            builder: "claude".to_string(),
            builder_model: "haiku".to_string(),
            escalate_model: "sonnet".to_string(),
            supervisor_model: "sonnet".to_string(),
            director_model: "opus".to_string(),
        }
    }
}

fn path() -> PathBuf {
    home_dir().join("roles.json")
}

pub fn load() -> Roles {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

pub fn save(r: &Roles) -> Result<(), String> {
    let text = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    std::fs::write(path(), text).map_err(|e| e.to_string())
}

pub fn builder_is_claude() -> bool {
    load().builder != "local"
}
