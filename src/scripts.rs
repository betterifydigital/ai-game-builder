// Scripts shipped inside the exe. refill.ps1 is rewritten at startup so updating
// the app also updates the planner; planner_rules.md is only created if missing.
use crate::config::home_dir;

const REFILL: &str = include_str!("../scripts/refill.ps1");
const RULES: &str = include_str!("../scripts/planner_rules.md");

// Always rewritten at startup so an app update also updates the agents.
const ALWAYS: [(&str, &str); 6] = [
    ("fixer.ps1", include_str!("../scripts/fixer.ps1")),
    ("claude_common.ps1", include_str!("../scripts/claude_common.ps1")),
    ("claude_loop.ps1", include_str!("../scripts/claude_loop.ps1")),
    ("agent_common.ps1", include_str!("../scripts/agent_common.ps1")),
    ("reviewer.ps1", include_str!("../scripts/reviewer.ps1")),
    ("qa.ps1", include_str!("../scripts/qa.ps1")),
];
const REVIEW_RULES: &str = include_str!("../scripts/review_rules.md");

pub fn install() {
    let home = home_dir();
    let refill = home.join("refill.ps1");
    if std::fs::read_to_string(&refill).map(|t| t != REFILL).unwrap_or(true) {
        let _ = std::fs::write(&refill, REFILL);
    }
    for (name, body) in ALWAYS {
        let f = home.join(name);
        if std::fs::read_to_string(&f).map(|c| c != body).unwrap_or(true) {
            let _ = std::fs::write(&f, body);
        }
    }
    let review_rules = home.join("review_rules.md");
    if !review_rules.exists() {
        let _ = std::fs::write(&review_rules, REVIEW_RULES);
    }
    let rules = home.join("planner_rules.md");
    // Rules without the v4 marker are replaced; the old file is kept as planner_rules.old.md.
    match std::fs::read_to_string(&rules) {
        Ok(t) if t.contains("planner rules v4") => {}
        Ok(t) => {
            let _ = std::fs::write(home.join("planner_rules.old.md"), t);
            let _ = std::fs::write(&rules, RULES);
        }
        Err(_) => {
            let _ = std::fs::write(&rules, RULES);
        }
    }
}
