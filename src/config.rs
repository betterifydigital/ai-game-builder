// Game list stored in projects.json next to the exe.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
pub struct Game {
    pub name: String,
    pub path: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    pub games: Vec<Game>,
}

// Folder that holds the exe, refill.ps1, planner_rules.md and projects.json.
pub fn home_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn config_path() -> PathBuf {
    home_dir().join("projects.json")
}

pub fn load() -> Config {
    if let Ok(text) = std::fs::read_to_string(config_path()) {
        if let Ok(cfg) = serde_json::from_str::<Config>(&text) {
            return cfg;
        }
    }
    let cfg = Config::default();
    save(&cfg);
    cfg
}

pub fn save(cfg: &Config) {
    if let Ok(text) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(config_path(), text);
    }
}
