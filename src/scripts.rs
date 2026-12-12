// Scripts shipped inside the exe. refill.ps1 is rewritten at startup so updating
// the app also updates the planner; planner_rules.md is only created if missing.
use crate::config::home_dir;

const REFILL: &str = include_str!("../scripts/refill.ps1");
const RULES: &str = include_str!("../scripts/planner_rules.md");

pub fn install() {
    let home = home_dir();
    let refill = home.join("refill.ps1");
    if std::fs::read_to_string(&refill).map(|t| t != REFILL).unwrap_or(true) {
        let _ = std::fs::write(&refill, REFILL);
    }
    let rules = home.join("planner_rules.md");
    if !rules.exists() {
        let _ = std::fs::write(&rules, RULES);
    }
}
