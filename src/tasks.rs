// Reads and appends to TASKS.md of a game project.
use std::path::Path;

#[derive(Default, Clone)]
pub struct TaskInfo {
    pub open: Vec<String>,
    pub done: usize,
    pub blocked: Vec<String>,
    pub recent_done: Vec<String>,
}

fn read_text(p: &Path) -> String {
    let bytes = std::fs::read(p).unwrap_or_default();
    String::from_utf8_lossy(&bytes).replace('\u{feff}', "")
}

pub fn read(project: &Path) -> TaskInfo {
    let mut info = TaskInfo::default();
    for line in read_text(&project.join("TASKS.md")).lines() {
        if let Some(rest) = line.strip_prefix("- [ ] ") {
            info.open.push(rest.to_string());
        } else if let Some(rest) = line.strip_prefix("- [x] ") {
            info.done += 1;
            info.recent_done.push(rest.to_string());
        } else if let Some(rest) = line.strip_prefix("- [!] ") {
            info.blocked.push(rest.to_string());
        }
    }
    let n = info.recent_done.len();
    if n > 8 {
        info.recent_done.drain(0..n - 8);
    }
    info
}

pub fn add(project: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let clean = text.replace(['\r', '\n'], " ");
    let path = project.join("TASKS.md");
    let existing = std::fs::read(&path).unwrap_or_default();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    if !existing.is_empty() && !existing.ends_with(b"\n") {
        file.write_all(b"\n")?;
    }
    file.write_all(format!("- [ ] {}\n", clean.trim()).as_bytes())
}

// Gives blocked tasks another chance. Scene-loading headless tests (they hang) are parked in
// parked-tasks.md next to the exe instead of being retried; every other blocked task is turned
// back into an open task with its failure note removed. TASKS.md is backed up first.
// Returns (retried, parked).
pub fn retry_blocked(project: &Path) -> Result<(usize, usize), String> {
    let path = project.join("TASKS.md");
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes).to_string();
    let home = crate::config::home_dir();
    let dir = home.join("restart-backups");
    let _ = std::fs::create_dir_all(&dir);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    std::fs::write(dir.join(format!("TASKS-{stamp}.md")), &bytes).map_err(|e| e.to_string())?;
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut retried, mut parked) = (0, 0);
    let mut out: Vec<String> = Vec::new();
    let mut parked_lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("- [!] ") {
            if rest.contains("SceneTree test") {
                parked_lines.push(line.to_string());
                parked += 1;
            } else {
                let clean = match rest.rfind(" (failed:") {
                    Some(i) => &rest[..i],
                    None => rest,
                };
                out.push(format!("- [ ] {clean}"));
                retried += 1;
            }
        } else {
            out.push(line.to_string());
        }
    }
    if retried + parked == 0 {
        return Ok((0, 0));
    }
    if !parked_lines.is_empty() {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("parked-tasks.md"))
            .map_err(|e| e.to_string())?;
        for l in &parked_lines {
            let _ = writeln!(f, "{l}");
        }
    }
    let mut body = out.join(nl);
    body.push_str(nl);
    let tmp = project.join("TASKS.md.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok((retried, parked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_adds() {
        let dir = std::env::temp_dir().join("agb_test_tasks");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("TASKS.md"),
            "- [x] a\r\n- [x] b\r\n- [!] c (failed: x)\r\n- [ ] d FILES: x.gd\r\n- [ ] e",
        )
        .unwrap();
        let t = read(&dir);
        assert_eq!((t.done, t.blocked.len(), t.open.len()), (2, 1, 2));
        add(&dir, "new\nline").unwrap();
        let t = read(&dir);
        assert_eq!(t.open.len(), 3);
        assert_eq!(t.open[2], "new line");
    }
}
