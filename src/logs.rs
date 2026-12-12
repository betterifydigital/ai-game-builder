// Reads the tail of loop.log (tolerates UTF-16 leftovers and git warnings).
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub fn tail(project: &Path, lines: usize) -> String {
    tail_file(&project.join("loop.log"), lines)
}

// Minutes since loop.log last changed. None when there is no log.
pub fn quiet_minutes(project: &Path) -> Option<u64> {
    let m = std::fs::metadata(project.join("loop.log")).ok()?.modified().ok()?;
    Some(std::time::SystemTime::now().duration_since(m).ok()?.as_secs() / 60)
}

// A task is "quiet" long enough to be worth a warning.
pub const STUCK_MINUTES: u64 = 30;

pub fn tail_file(path: &Path, lines: usize) -> String {
    let Ok(mut file) = std::fs::File::open(path) else {
        return "(no log yet)".to_string();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(65536)));
    let mut buf = Vec::new();
    let _ = file.read_to_end(&mut buf);
    buf.retain(|b| *b != 0);
    let text = String::from_utf8_lossy(&buf)
        .replace('\u{feff}', "")
        .replace('\u{fffd}', "");
    let all: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("warning: in the working copy"))
        .collect();
    let from = all.len().saturating_sub(lines);
    all[from..].join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn tail_skips_git_warnings() {
        let dir = std::env::temp_dir().join("agb_test_logs");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("loop.log"),
            "one\nwarning: in the working copy of 'x', CRLF will be replaced\ntwo\nthree\n",
        )
        .unwrap();
        assert_eq!(super::tail(&dir, 2), "two\nthree");
    }
}
