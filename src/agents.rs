// Reviewer and QA agents: settings (agents.json) and the results the scripts write for each game.
use crate::config::home_dir;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct AgentSettings {
    pub reviewer_provider: String, // "same" (as planner), "claude", "codex" or "off"
    pub review_every: u32,         // review after this many new AI commits
    pub review_max_per_day: u32,
    pub qa_on: bool,
    pub qa_ai: String,      // "none" (plain tasks), "same", "local", "claude" or "codex"
    pub local_model: String, // empty = the model the game's loop uses
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings { reviewer_provider: "same".to_string(), review_every: 8, review_max_per_day: 40, qa_on: true, qa_ai: "none".to_string(), local_model: String::new() }
    }
}

fn settings_path() -> PathBuf {
    home_dir().join("agents.json")
}

pub fn load() -> AgentSettings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

pub fn save(s: &AgentSettings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(settings_path(), text).map_err(|e| e.to_string())
}

// Same rule as ProjectKey in agent_common.ps1.
pub fn key(path: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in path.trim_end_matches(['\\', '/']).chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    out
}

#[derive(Clone, Default, Debug)]
pub struct ReviewEntry {
    pub time: String,
    pub commits: u64,
    pub verdict: String, // ok, problem, unclear
    pub summary: String,
    pub tasks: Vec<String>,
}

#[derive(Clone, Default, Debug)]
pub struct Failure {
    pub kind: String,
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Default, Debug)]
pub struct QaResult {
    pub time: String,
    pub commit: String,
    pub ok: bool,
    pub tests_total: u64,
    pub tests_failed: u64,
    pub seconds: u64,
    pub error: String,
    pub failures: Vec<Failure>,
}

fn read_json(name: String) -> Option<Value> {
    let text = std::fs::read_to_string(home_dir().join(name)).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

// PowerShell writes a single item as an object, several as an array: accept both.
fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    }
}

pub fn parse_reviews(v: &Value) -> Vec<ReviewEntry> {
    items(v)
        .iter()
        .map(|e| ReviewEntry {
            time: s(e, "time"),
            commits: e.get("commits").and_then(|x| x.as_u64()).unwrap_or(0),
            verdict: s(e, "verdict"),
            summary: s(e, "summary"),
            tasks: items(e.get("tasks").unwrap_or(&Value::Null)).iter().filter_map(|t| t.as_str().map(String::from)).collect(),
        })
        .collect()
}

pub fn parse_qa(v: &Value) -> QaResult {
    QaResult {
        time: s(v, "time"),
        commit: s(v, "commit"),
        ok: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
        tests_total: v.get("tests_total").and_then(|x| x.as_u64()).unwrap_or(0),
        tests_failed: v.get("tests_failed").and_then(|x| x.as_u64()).unwrap_or(0),
        seconds: v.get("seconds").and_then(|x| x.as_u64()).unwrap_or(0),
        error: s(v, "error"),
        failures: items(v.get("failures").unwrap_or(&Value::Null))
            .iter()
            .map(|f| Failure { kind: s(f, "kind"), name: s(f, "name"), detail: s(f, "detail") })
            .collect(),
    }
}

pub fn reviews(path: &str) -> Vec<ReviewEntry> {
    read_json(format!("review_{}.json", key(path))).map(|v| parse_reviews(&v)).unwrap_or_default()
}

pub fn qa(path: &str) -> Option<QaResult> {
    read_json(format!("qa_{}.json", key(path))).map(|v| parse_qa(&v))
}

// "2026-12-11T20:41:03" -> "2026-12-11 20:41"
pub fn nice_time(t: &str) -> String {
    t.replace('T', " ").chars().take(16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_matches_powershell_rule() {
        assert_eq!(key(r"C:\Games\ViaNera"), "c_games_vianera");
        assert_eq!(key("C:/Games/ViaNera/"), "c_games_vianera");
    }

    #[test]
    fn parses_single_object_and_array() {
        let one: Value = serde_json::from_str(r#"{"time":"2026-12-11T20:41:03","commits":3,"verdict":"problem","summary":"x","tasks":"- [ ] a FILES: b"}"#).unwrap();
        let r = parse_reviews(&one);
        assert_eq!((r.len(), r[0].tasks.len(), r[0].verdict.as_str()), (1, 1, "problem"));
        let many: Value = serde_json::from_str(r#"[{"verdict":"ok","tasks":[]},{"verdict":"ok","tasks":[]}]"#).unwrap();
        assert_eq!(parse_reviews(&many).len(), 2);
    }

    #[test]
    fn parses_qa_with_one_failure() {
        let v: Value = serde_json::from_str(r#"{"ok":false,"tests_total":4,"tests_failed":1,"seconds":42,"failures":{"kind":"test","name":"test_a.gd","detail":"FAIL x"}}"#).unwrap();
        let q = parse_qa(&v);
        assert_eq!((q.ok, q.tests_total, q.failures.len()), (false, 4, 1));
        assert_eq!(nice_time("2026-12-11T20:41:03"), "2026-12-11 20:41");
    }
}
