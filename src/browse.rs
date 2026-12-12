// Browse the Ollama model library from inside the app (search by name, list sizes).
// Reads ollama.com pages with curl.exe; if the page layout changes the lists come back empty
// and the user can still type a model name by hand.
use std::process::Stdio;

fn fetch(url: &str) -> Option<String> {
    let out = crate::update::curl()
        .args(["-sfL", "--max-time", "25", url])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

fn ok_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

// Every distinct <name> from links like /library/<name>, in page order.
pub fn parse_names(html: &str) -> Vec<String> {
    let key = "/library/";
    let mut v: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(key) {
        let tail = &rest[i + key.len()..];
        let name: String = tail.chars().take_while(|c| ok_char(*c)).collect();
        if !name.is_empty() && !v.contains(&name) {
            v.push(name);
        }
        rest = tail;
    }
    v
}

// Every distinct tag from links like /library/<model>:<tag>.
pub fn parse_tags(html: &str, model: &str) -> Vec<String> {
    let key = format!("/library/{model}:");
    let mut v: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(&key) {
        let tail = &rest[i + key.len()..];
        let tag: String = tail.chars().take_while(|c| ok_char(*c)).collect();
        if !tag.is_empty() && !v.contains(&tag) {
            v.push(tag);
        }
        rest = tail;
    }
    v
}

// Search the library. An empty query lists the popular models that support tools.
pub fn search(query: &str) -> Option<Vec<String>> {
    let q: String = query.trim().chars().filter(|c| ok_char(*c) || *c == ' ').collect::<String>().replace(' ', "+");
    let url = if q.is_empty() {
        "https://ollama.com/search?c=tools".to_string()
    } else {
        format!("https://ollama.com/search?q={q}")
    };
    let names = parse_names(&fetch(&url)?);
    if names.is_empty() { None } else { Some(names) }
}

// The ready-to-pull names for one model, like qwen2.5-coder:14b. Sizes first.
pub fn tags(model: &str) -> Option<Vec<String>> {
    let mut t = parse_tags(&fetch(&format!("https://ollama.com/library/{model}/tags"))?, model);
    t.retain(|x| x != "latest");
    t.sort_by_key(|x| (!x.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false), x.len(), x.clone()));
    if t.is_empty() { None } else { Some(t) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_links() {
        let h = r#"<a href="/library/qwen3-coder"> x <a href="/library/qwen3-coder"> <a href="/library/devstral">"#;
        assert_eq!(parse_names(h), vec!["qwen3-coder", "devstral"]);
        let t = r#"href="/library/devstral:24b" href="/library/devstral:latest" href="/library/devstral:24b""#;
        assert_eq!(parse_tags(t, "devstral"), vec!["24b", "latest"]);
    }
}
