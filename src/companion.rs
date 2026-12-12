// Companion web server: the phone opens one page that controls every game in the app.
// Listens on the Tailscale address when there is one (else all addresses), key required for data.
use crate::{config, logs, metrics, procs, stats, tasks};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const PORT: u16 = 8770;
const PAGE: &str = include_str!("../assets/companion.html");
const MANIFEST: &str = include_str!("../assets/manifest.webmanifest");
const SW: &str = include_str!("../assets/sw.js");
const ICON_192: &[u8] = include_bytes!("../assets/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../assets/icon-512.png");

#[derive(Clone)]
pub struct Info {
    pub key: String,
    pub bind: String,
    pub error: Option<String>,
}

fn key_file() -> PathBuf {
    config::home_dir().join("companion.key")
}

fn make_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    while out.len() < 24 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        out.push_str(&format!("{:x}", h.finish()));
    }
    out.truncate(24);
    out
}

pub fn load_key() -> String {
    if let Ok(k) = std::fs::read_to_string(key_file()) {
        if k.trim().len() >= 16 {
            return k.trim().to_string();
        }
    }
    let k = make_key();
    let _ = std::fs::write(key_file(), &k);
    k
}

// The Tailscale IPv4 address of this computer, if Tailscale is installed and connected.
pub fn tailscale_ip() -> Option<String> {
    let mut cmd = Command::new("tailscale");
    cmd.arg("ip").arg("-4").stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().ok()?;
    let ip = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
    if ip.split('.').count() == 4 { Some(ip) } else { None }
}

// Starts the server in the background and reports where it listens.
pub fn start(lines: procs::Lines, live: Arc<Mutex<Option<metrics::Sample>>>) -> Info {
    crate::pathenv::refresh();
    let key = load_key();
    let ts = tailscale_ip();
    let bind = ts.clone().unwrap_or_else(|| "0.0.0.0".to_string());
    // After an auto update the old app may still hold the port for a moment: retry for 30 s.
    let mut tries = 0;
    let first = loop {
        match TcpListener::bind((bind.as_str(), PORT)) {
            Err(e) if tries < 30 && e.raw_os_error() == Some(10048) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            other => break other,
        }
    };
    let listener = match first {
        Ok(l) => l,
        Err(e) => return Info { key, bind, error: Some(format!("Could not open port {PORT}: {e}")) },
    };
    let cache: Arc<Mutex<(Instant, String, Option<stats::Stats>)>> =
        Arc::new(Mutex::new((Instant::now() - Duration::from_secs(60), String::new(), None)));
    // Also listen on this computer only: Tailscale's https front door talks to 127.0.0.1.
    let mut listeners = vec![listener];
    if bind != "127.0.0.1" {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", PORT)) {
            listeners.push(l);
        }
    }
    for listener in listeners {
        let (lines, live, cache, k) = (lines.clone(), live.clone(), cache.clone(), key.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (lines, live, cache, key) = (lines.clone(), live.clone(), cache.clone(), k.clone());
                std::thread::spawn(move || {
                    let _ = handle(stream, &key, &lines, &live, &cache);
                });
            }
        });
    }
    // An https front door set up by an older version pointed at the Tailscale address. Point it at this computer instead.
    if let (Some(ip), Some(st)) = (ts.clone(), ts_out(&["serve", "status"])) {
        if st.contains(&format!("{ip}:{PORT}")) {
            std::thread::spawn(move || {
                let _ = enable_https(&ip);
            });
        }
    }
    Info { key, bind, error: None }
}

struct Req {
    method: String,
    path: String,
    query: String,
    key: String,
    body: String,
}

fn read_req(s: &mut TcpStream) -> Option<Req> {
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let head_end;
    loop {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            head_end = i + 4;
            break;
        }
        if buf.len() > 16384 {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    let (mut key, mut len) = (String::new(), 0usize);
    for l in lines {
        let low = l.to_lowercase();
        if let Some(v) = low.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        if low.starts_with("x-key:") {
            key = l[6..].trim().to_string();
        }
    }
    let len = len.min(8192);
    let mut body = buf[head_end..].to_vec();
    while body.len() < len {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some(Req { method, path, query, key, body: String::from_utf8_lossy(&body).to_string() })
}

fn reply(s: &mut TcpStream, code: &str, ctype: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: {ctype}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body.as_bytes());
}

fn reply_bytes(s: &mut TcpStream, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: max-age=86400\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn param(q: &str, name: &str) -> Option<String> {
    q.split('&').find_map(|p| p.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| v.to_string()))
}

// Constant-time-ish comparison so the key cannot be guessed from timing.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn handle(
    mut s: TcpStream,
    key: &str,
    lines: &procs::Lines,
    live: &Arc<Mutex<Option<metrics::Sample>>>,
    cache: &Arc<Mutex<(Instant, String, Option<stats::Stats>)>>,
) -> Option<()> {
    let r = read_req(&mut s)?;
    if r.path == "/" {
        reply(&mut s, "200 OK", "text/html", PAGE);
        return Some(());
    }
    match r.path.as_str() {
        "/manifest.webmanifest" => {
            reply(&mut s, "200 OK", "application/manifest+json", MANIFEST);
            return Some(());
        }
        "/sw.js" => {
            reply(&mut s, "200 OK", "application/javascript", SW);
            return Some(());
        }
        "/icon-192.png" => {
            reply_bytes(&mut s, "image/png", ICON_192);
            return Some(());
        }
        "/icon-512.png" => {
            reply_bytes(&mut s, "image/png", ICON_512);
            return Some(());
        }
        _ => {}
    }
    if !r.path.starts_with("/api/") {
        reply(&mut s, "404 Not Found", "text/plain", "not found");
        return Some(());
    }
    if !same(&r.key, key) {
        reply(&mut s, "401 Unauthorized", "application/json", "{\"error\":\"key\"}");
        return Some(());
    }
    let cfg = config::load();
    let idx: usize = param(&r.query, "game").and_then(|g| g.parse().ok()).unwrap_or(0);
    let Some(game) = cfg.games.get(idx).or_else(|| cfg.games.first()).cloned() else {
        reply(&mut s, "200 OK", "application/json", "{\"games\":[],\"sel\":0,\"open\":[],\"done\":0,\"blocked\":[],\"recent\":[],\"log\":\"\",\"planner_log\":\"\",\"perf\":null,\"live\":null}");
        return Some(());
    };
    let snapshot: Vec<String> = lines.lock().map(|l| l.clone()).unwrap_or_default();
    let body: Value = match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/api/state") => {
            let info = tasks::read(Path::new(&game.path));
            let log = logs::tail(Path::new(&game.path), 40);
            let idle = log.lines().last().map(|l| l.contains("no open tasks")).unwrap_or(false);
            let games: Vec<Value> = cfg
                .games
                .iter()
                .map(|g| {
                    json!({"name": g.name, "loop": procs::is_running(&snapshot, "loop.ps1", &g.path),
                           "planner": procs::is_running(&snapshot, "refill.ps1", &g.path),
                           "idle": g.path == game.path && idle,
                           "stopping": procs::stop_file_exists(&g.path),
                           "quiet": logs::quiet_minutes(Path::new(&g.path))})
                })
                .collect();
            let perf = {
                let mut c = cache.lock().ok()?;
                if c.1 != game.path || c.0.elapsed() > Duration::from_secs(30) {
                    c.0 = Instant::now();
                    c.1 = game.path.clone();
                    c.2 = stats::load(&game.path);
                }
                c.2.clone()
            };
            let perf_json = perf.map(|p| {
                json!({"done_today": p.done_today, "done_7": p.done_7, "success_pct": p.success_pct, "avg_min": p.avg_min,
                       "days": p.days.iter().map(|d| json!([d.0, d.1, d.2])).collect::<Vec<_>>(),
                       "rows": p.rows.iter().map(|r| json!({"subject": r.subject, "ok": r.ok, "minutes": r.minutes,
                                  "ram": r.ram_avg_gb, "gpu": r.gpu_avg})).collect::<Vec<_>>()})
            });
            let live_json = live.lock().ok().and_then(|g| *g).filter(|m| metrics::now() - m.ts < 60).map(|m| {
                json!({"ram_used": m.ram_used, "ram_total": m.ram_total, "ollama": m.ollama, "gpu": m.gpu, "vram": m.vram, "vram_total": m.vram_total})
            });
            let last_line = log.lines().rev().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("").to_string();
            let low = last_line.to_lowercase();
            let stage = if low.contains("godot") || low.contains("test") || low.contains("gate") || low.contains("check") {
                "Running the quality checks"
            } else if low.contains("commit") {
                "Saving the finished work"
            } else if low.contains("applied edit") || low.contains("tokens") || low.contains("aider") {
                "Writing code"
            } else if low.contains("no open tasks") {
                "Waiting for tasks"
            } else {
                "Working"
            };
            let last_short: String = last_line.chars().take(160).collect();
            json!({"stage": stage, "last_line": last_short, "games": games, "sel": cfg.games.iter().position(|g| g.path == game.path).unwrap_or(0),
                   "open": info.open, "done": info.done, "blocked": info.blocked,
                   "recent": info.recent_done.iter().rev().take(8).collect::<Vec<_>>(),
                   "log": log, "planner_log": logs::tail_file(&config::home_dir().join("refill.log"), 8),
                   "perf": perf_json, "live": live_json})
        }
        ("POST", "/api/start") => {
            let missing = crate::setup::missing(&game.path);
            if !missing.is_empty() {
                json!({"msg": format!("Cannot start: missing {}", missing.join(", "))})
            } else {
                let mut notes = Vec::new();
                if !procs::is_running(&snapshot, "loop.ps1", &game.path) {
                    notes.push(match procs::start_loop(&game.path) { Ok(()) => "AI loop started".to_string(), Err(e) => e });
                }
                if !procs::is_running(&snapshot, "refill.ps1", &game.path) {
                    notes.push(match procs::start_planner(&game.path) { Ok(()) => "planner started".to_string(), Err(e) => e });
                }
                json!({"msg": if notes.is_empty() { "Already running".to_string() } else { notes.join(", ") }})
            }
        }
        ("POST", "/api/stop") => {
            json!({"msg": match procs::request_stop(&game.path) { Ok(()) => "Stop requested, ends after the current task".to_string(), Err(e) => e }})
        }
        ("POST", "/api/restart") => {
            procs::restart_loop(&game.path);
            json!({"msg": "Restarting the loop. Unsaved changes are backed up first, nothing is deleted."})
        }
        ("POST", "/api/restart_ollama") => {
            procs::restart_ollama(&game.path);
            json!({"msg": "Restarting Ollama and then the loop, about 30 seconds."})
        }
        ("POST", "/api/add") => {
            let text = r.body.trim();
            if text.is_empty() {
                json!({"msg": "Empty task"})
            } else {
                json!({"msg": match tasks::add(Path::new(&game.path), text) { Ok(()) => "Task added".to_string(), Err(e) => e.to_string() }})
            }
        }
        _ => json!({"error": "unknown"}),
    };
    reply(&mut s, "200 OK", "application/json", &body.to_string());
    Some(())
}

// Adds a Windows firewall rule for the companion port (Tailscale addresses only). Asks for admin.
pub fn open_firewall() -> Result<(), String> {
    let rule = format!(
        "New-NetFirewallRule -DisplayName 'AI Game Builder Companion' -Direction Inbound -Protocol TCP -LocalPort {PORT} -RemoteAddress 100.64.0.0/10,LocalSubnet -Action Allow -Profile Any"
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &format!("Start-Process powershell -Verb RunAs -ArgumentList '-NoProfile','-Command','{rule}'")])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn ts_out(args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("tailscale");
    cmd.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let o = cmd.output().ok()?;
    Some(format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

// The https address Tailscale serves our page on, if `tailscale serve` is set up for it.
pub fn https_url() -> Option<String> {
    let text = ts_out(&["serve", "status"])?;
    if !text.contains(&PORT.to_string()) {
        return None;
    }
    text.split_whitespace().find(|w| w.starts_with("https://")).map(|w| w.trim_end_matches('/').to_string())
}

// Turns on Tailscale's HTTPS in front of the page. Returns the https address or a plain-words problem.
pub fn enable_https(ip: &str) -> Result<String, String> {
    let _ = ip;
    let target = format!("http://127.0.0.1:{PORT}");
    let out = ts_out(&["serve", "--bg", "--https=443", &target]).ok_or("Tailscale is not installed or not in PATH")?;
    if let Some(url) = https_url() {
        return Ok(url);
    }
    let low = out.to_lowercase();
    if low.contains("https") && (low.contains("not enabled") || low.contains("enable") || low.contains("admin")) {
        return Err("Tailscale HTTPS is off for your account. In the Tailscale admin page open DNS, turn on MagicDNS and HTTPS Certificates, then press this again.".to_string());
    }
    Err(format!("Could not enable HTTPS: {}", out.lines().take(3).collect::<Vec<_>>().join(" ")))
}
