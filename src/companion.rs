use crate::config::{self, Config};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize)]
pub struct CompanionPayload {
    pub platform: String,
    pub title: String,
    pub subtitle: String,
    pub artwork_url: Option<String>,
    pub is_playing: bool,
    pub position_secs: Option<u64>,
    pub duration_secs: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct CompanionState {
    pub data: CompanionPayload,
    pub updated_at: Instant,
}

pub type SharedCompanion = Arc<Mutex<Option<CompanionState>>>;

pub type WakeSignal = Arc<(Mutex<bool>, Condvar)>;

pub fn notify_wake(wake: &WakeSignal) {
    let (lock, cvar) = &**wake;
    if let Ok(mut pending) = lock.lock() {
        *pending = true;
        cvar.notify_one();
    }
}

fn generate_token() -> String {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 24];
    let _ = rng.fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers.lines().skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            Some(v.trim())
        } else {
            None
        }
    })
}

const OFFICIAL_LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

fn write_response(stream: &mut std::net::TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn read_http_request(stream: &mut std::net::TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(8192);
    let mut chunk = [0u8; 4096];
    let mut expected_len: Option<usize> = None;
    let mut header_end: Option<usize> = None;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 64 * 1024 {
                    return None;
                }
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&buf[..pos]);
                        expected_len = header_value(&headers, "content-length")
                            .and_then(|v| v.parse::<usize>().ok());
                    }
                }
                if let Some(hend) = header_end {
                    let body_len = buf.len().saturating_sub(hend);
                    if body_len >= expected_len.unwrap_or(0) {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn start_server(
    shared: SharedCompanion,
    wake: WakeSignal,
    cfg: Arc<Mutex<Config>>,
    cfg_version: Arc<AtomicU64>,
) -> u16 {
    let preferred_port = cfg
        .lock()
        .map(|c| c.general.companion_port)
        .unwrap_or(config::DEFAULT_COMPANION_PORT)
        .max(1024);

    let mut bound: Option<(TcpListener, u16)> = None;
    for offset in 0..=5u16 {
        let port = preferred_port.saturating_add(offset);
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            bound = Some((listener, port));
            break;
        }
    }

    let Some((listener, actual_port)) = bound else {
        return preferred_port;
    };

    let csrf_token = generate_token();

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
            let _ = stream.set_nodelay(true);
            let Some(req) = read_http_request(&mut stream) else {
                continue;
            };
            let Some((headers, raw_body)) = req.split_once("\r\n\r\n") else {
                continue;
            };
            let first_line = headers.lines().next().unwrap_or("");

            // Handle CORS + Private Network Access preflight for companion extension
            if first_line.starts_with("OPTIONS ") {
                let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
                continue;
            }

            if first_line.starts_with("GET /health ") {
                let body = format!(r#"{{"ok":true,"port":{actual_port}}}"#);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                continue;
            }

            if first_line.starts_with("GET /logo.png ") {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nCache-Control: public, max-age=86400\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    OFFICIAL_LOGO_PNG.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(OFFICIAL_LOGO_PNG);
                continue;
            }

            if first_line.starts_with("GET /settings ") {
                let html = SETTINGS_HTML
                    .replace("__CSRF_TOKEN__", &csrf_token)
                    .replace("__DEFAULT_APP_ID__", config::DEFAULT_DISCORD_APP_ID)
                    .replace("__ACTUAL_PORT__", &actual_port.to_string());
                write_response(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
                continue;
            }

            if first_line.starts_with("GET /api/config ") {
                let supplied = header_value(headers, "x-feather-token").unwrap_or("");
                if supplied != csrf_token {
                    write_response(&mut stream, "403 Forbidden", "application/json", r#"{"error":"Forbidden"}"#);
                    continue;
                }
                let snapshot = cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let body = serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_string());
                write_response(&mut stream, "200 OK", "application/json", &body);
                continue;
            }

            if first_line.starts_with("POST /api/config ") {
                let supplied = header_value(headers, "x-feather-token").unwrap_or("");
                if supplied != csrf_token {
                    write_response(&mut stream, "403 Forbidden", "application/json", r#"{"error":"Forbidden"}"#);
                    continue;
                }
                match serde_json::from_str::<Config>(raw_body.trim()) {
                    Ok(mut next) => {
                        next.general.companion_port = next.general.companion_port.clamp(1024, 65535);
                        if next.general.discord_app_id.trim().is_empty() {
                            next.general.discord_app_id = config::DEFAULT_DISCORD_APP_ID.to_string();
                        }
                        if let Err(err) = config::save(&next) {
                            let body = serde_json::json!({ "error": err }).to_string();
                            write_response(&mut stream, "500 Internal Server Error", "application/json", &body);
                        } else {
                            {
                                let mut guard = cfg.lock().unwrap_or_else(|e| e.into_inner());
                                *guard = next.clone();
                            }
                            cfg_version.fetch_add(1, Ordering::Release);
                            notify_wake(&wake);
                            let body = serde_json::json!({ "ok": true, "config": next }).to_string();
                            write_response(&mut stream, "200 OK", "application/json", &body);
                        }
                    }
                    Err(err) => {
                        let body = serde_json::json!({ "error": format!("Invalid settings: {err}") }).to_string();
                        write_response(&mut stream, "400 Bad Request", "application/json", &body);
                    }
                }
                continue;
            }

            if first_line.starts_with("POST /update ") {
                let body = raw_body.trim();
                if let Ok(mut payload) = serde_json::from_str::<CompanionPayload>(body) {
                    payload.platform = payload.platform.chars().take(64).collect();
                    payload.title = payload.title.chars().take(128).collect();
                    payload.subtitle = payload.subtitle.chars().take(128).collect();
                    payload.artwork_url = payload
                        .artwork_url
                        .filter(|u| u.starts_with("https://") && u.len() <= 512);
                    let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = Some(CompanionState {
                        data: payload,
                        updated_at: Instant::now(),
                    });
                    drop(guard);
                    notify_wake(&wake);
                }
            }

            let resp = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    actual_port
}

const SETTINGS_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>Settings | FeatherRPC</title>
<style>
  :root {
    color-scheme: light;
    --bg: #f6f7f9;
    --surface: #ffffff;
    --surface-soft: #f2f4f7;
    --ink: #111318;
    --muted: #4b5563;
    --subtle: #6b7280;
    --accent: #0284c7;
    --accent-hover: #0369a1;
    --accent-soft: #f0f9ff;
    --border: rgba(15, 23, 42, 0.09);
    --shadow: 0 1px 2px rgba(15, 23, 42, 0.04), 0 8px 24px rgba(15, 23, 42, 0.03);
    --track-off: #cbd5e1;
    --ok: #059669;
  }
  @media (prefers-color-scheme: dark) {
    :root {
      color-scheme: dark;
      --bg: #0f1012;
      --surface: #16181c;
      --surface-soft: #1d2025;
      --ink: #f2f3f5;
      --muted: #a1a6af;
      --subtle: #787e88;
      --accent: #38bdf8;
      --accent-hover: #7dd3fc;
      --accent-soft: #1a1d22;
      --border: rgba(255, 255, 255, 0.08);
      --shadow: none;
      --track-off: #2e3239;
      --ok: #34d399;
    }
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    min-height: 100vh;
    font: 14px/1.55 "Plus Jakarta Sans", "Segoe UI Variable", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    background: var(--bg);
    color: var(--ink);
    padding: 28px 18px 48px;
    -webkit-font-smoothing: antialiased;
  }
  .wrap { max-width: 780px; margin: 0 auto; display: flex; flex-direction: column; gap: 16px; }
  header {
    display: flex; align-items: center; justify-content: space-between; gap: 14px;
    padding: 12px 16px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 999px;
    box-shadow: var(--shadow);
  }
  .brand { display: flex; align-items: center; gap: 11px; min-width: 0; }
  .logo {
    width: 34px; height: 34px; border-radius: 10px;
    object-fit: cover; flex-shrink: 0; display: block;
  }
  .brand-copy { min-width: 0; }
  .brand-copy h1 { font-size: 16px; font-weight: 700; letter-spacing: -0.02em; line-height: 1.2; }
  .sub { font-size: 11.5px; color: var(--subtle); }
  .save-btn {
    height: 36px; padding: 0 18px; border-radius: 999px; border: 0;
    background: var(--accent); color: #fff; font: inherit; font-weight: 650; font-size: 13px;
    cursor: pointer; flex-shrink: 0;
    transition: transform .14s ease, background-color .18s ease;
  }
  @media (prefers-color-scheme: dark) { .save-btn { color: #0c0f14; } }
  .save-btn:hover { background: var(--accent-hover); transform: translateY(-1px); }
  .save-btn:active { transform: scale(0.97); }
  .card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 18px;
    padding: 20px;
    box-shadow: var(--shadow);
    display: flex; flex-direction: column; gap: 14px;
  }
  .card-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
  .card h2 { font-size: 14.5px; font-weight: 700; letter-spacing: -0.015em; }
  .card-desc { font-size: 12px; color: var(--subtle); margin-top: 2px; }
  .onboard {
    background: var(--accent-soft);
    border-color: var(--border);
  }
  .steps { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; }
  .step {
    background: var(--surface); border: 1px solid var(--border); border-radius: 14px;
    padding: 12px; display: flex; flex-direction: column; gap: 4px;
  }
  .step b { font-size: 11px; color: var(--accent); letter-spacing: 0.04em; text-transform: uppercase; }
  .step strong { font-size: 12.5px; font-weight: 650; }
  .step span { font-size: 11.5px; color: var(--muted); line-height: 1.4; }
  .ghost-btn {
    border: 1px solid var(--border); background: var(--surface); color: var(--ink);
    border-radius: 999px; height: 30px; padding: 0 12px; font: inherit; font-size: 12px; font-weight: 600;
    cursor: pointer; flex-shrink: 0;
  }
  .ghost-btn:hover { border-color: var(--accent); color: var(--accent); }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(175px, 1fr)); gap: 9px; }
  .switch-row {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    padding: 10px 12px; border-radius: 13px;
    border: 1px solid var(--border); background: var(--surface-soft);
    cursor: pointer; user-select: none;
    transition: border-color .16s ease, background-color .16s ease;
  }
  .switch-row:hover { border-color: color-mix(in srgb, var(--accent) 45%, var(--border)); }
  .switch-label { display: flex; flex-direction: column; min-width: 0; }
  .switch-label strong { font-size: 13px; font-weight: 600; line-height: 1.25; }
  .switch-label small { font-size: 11px; color: var(--subtle); }
  .switch { position: relative; width: 40px; height: 22px; flex: 0 0 40px; }
  .switch input { position: absolute; opacity: 0; width: 0; height: 0; }
  .slider {
    position: absolute; inset: 0; border-radius: 999px;
    background: var(--track-off);
    transition: background-color .22s cubic-bezier(.22, 1, .36, 1);
  }
  .slider::before {
    content: ""; position: absolute; left: 3px; top: 3px;
    width: 16px; height: 16px; border-radius: 50%;
    background: #fff; box-shadow: 0 1px 3px rgba(15, 23, 42, 0.25);
    transition: transform .22s cubic-bezier(.22, 1, .36, 1);
  }
  .switch input:checked + .slider { background: var(--accent); }
  .switch input:checked + .slider::before { transform: translateX(18px); }
  .switch input:focus-visible + .slider { outline: 2px solid var(--accent); outline-offset: 2px; }
  label.field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; font-weight: 600; color: var(--muted); }
  .field-hint { font-size: 11px; font-weight: 400; color: var(--subtle); }
  .input-row { display: flex; gap: 8px; align-items: center; }
  input[type=text], input[type=number] {
    width: 100%; height: 38px; border-radius: 11px;
    border: 1px solid var(--border); background: var(--surface-soft);
    color: var(--ink); padding: 0 12px; font: inherit; font-size: 13px;
    transition: border-color .16s ease, box-shadow .16s ease;
  }
  input[type=text]:focus, input[type=number]:focus {
    outline: none; border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 16%, transparent);
  }
  .advanced-box {
    border-top: 1px solid var(--border);
    padding-top: 12px;
  }
  .advanced-box summary {
    cursor: pointer;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--muted);
    list-style: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    user-select: none;
  }
  .advanced-box summary::-webkit-details-marker { display: none; }
  .advanced-box summary::before {
    content: "▸";
    display: inline-block;
    font-size: 11px;
    transition: transform .16s ease;
  }
  .advanced-box[open] summary::before { transform: rotate(90deg); }
  .advanced-box summary:hover { color: var(--ink); }
  .advanced-grid { margin-top: 12px; }
  footer {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    padding: 4px 6px; font-size: 12px; color: var(--subtle);
  }
  footer a { color: inherit; text-decoration: none; }
  footer a:hover { color: var(--accent); }
  #status { font-weight: 500; }
  #status.ok { color: var(--ok); }
  @media (max-width: 640px) {
    .row, .steps { grid-template-columns: 1fr; }
    header { border-radius: 20px; }
  }
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div class="brand">
      <img class="logo" src="/logo.png" alt="FeatherRPC" />
      <div class="brand-copy">
        <h1>FeatherRPC Settings</h1>
        <div class="sub">Local settings · listening on 127.0.0.1:__ACTUAL_PORT__</div>
      </div>
    </div>
    <button class="save-btn" id="save">Save changes</button>
  </header>

  <section class="card onboard" id="onboard">
    <div class="card-head">
      <div>
        <h2>Quick setup</h2>
        <p class="card-desc">Everything runs locally on your PC — no account needed.</p>
      </div>
      <button type="button" class="ghost-btn" id="dismiss-onboard">Got it</button>
    </div>
    <div class="steps">
      <div class="step"><b>Step 1</b><strong>Open Discord</strong><span>Keep Discord desktop running so FeatherRPC can connect over IPC.</span></div>
      <div class="step"><b>Step 2</b><strong>Play media</strong><span>Desktop apps work automatically. Load the optional browser extension for web tabs.</span></div>
      <div class="step"><b>Step 3</b><strong>Choose what shows</strong><span>Flip any platform toggle or add private keywords below, then save.</span></div>
    </div>
  </section>

  <section class="card">
    <div class="card-head">
      <div>
        <h2>General &amp; Privacy</h2>
        <p class="card-desc">Control presence visibility, filters, and local companion options.</p>
      </div>
    </div>
    <div class="row">
      <label class="switch-row">
        <span class="switch-label"><strong>Privacy Mode</strong><small>Temporarily hide all activity</small></span>
        <span class="switch"><input type="checkbox" id="privacy_mode" /><span class="slider"></span></span>
      </label>
      <label class="switch-row">
        <span class="switch-label"><strong>Show Timestamps</strong><small>Display elapsed / remaining time</small></span>
        <span class="switch"><input type="checkbox" id="show_timestamps" /><span class="slider"></span></span>
      </label>
    </div>
    <div class="row">
      <label class="field">Defer to native apps
        <input type="text" id="defer_apps" placeholder="spotify, crunchyroll" />
        <span class="field-hint">Comma-separated apps Discord handles natively.</span>
      </label>
      <label class="field">Hide keywords
        <input type="text" id="hide_keywords" placeholder="incognito, private, password" />
        <span class="field-hint">Skip presence if a title or artist contains these words.</span>
      </label>
    </div>
    <details class="advanced-box">
      <summary>Advanced</summary>
      <div class="row advanced-grid">
        <label class="field">Discord App ID (optional override)
          <div class="input-row">
            <input type="text" id="discord_app_id" />
            <button type="button" class="ghost-btn" id="reset-app-id" title="Restore built-in App ID">Reset</button>
          </div>
          <span class="field-hint">Built-in ID included. Leave as-is unless you created your own Discord app.</span>
        </label>
        <label class="field">Companion port
          <input type="number" id="companion_port" min="1024" max="65535" />
          <span class="field-hint">Default 46273. Restart FeatherRPC after changing.</span>
        </label>
      </div>
    </details>
  </section>

  <section class="card">
    <div class="card-head">
      <div>
        <h2>Platforms</h2>
        <p class="card-desc">Enable or pause Rich Presence for each supported app or service.</p>
      </div>
    </div>
    <div class="grid" id="platforms"></div>
  </section>

  <footer>
    <span id="status">Loaded config.toml</span>
    <span>© <a href="https://kuberbassi.com" target="_blank" rel="noreferrer">Kuber Bassi</a> · <a href="https://feather.kuberbassi.com/" target="_blank" rel="noreferrer">feather.kuberbassi.com</a></span>
  </footer>
</div>
<script>
const TOKEN = "__CSRF_TOKEN__";
const DEFAULT_APP_ID = "__DEFAULT_APP_ID__";
const PLATFORMS = [
  ["youtube_music","YouTube Music"],["apple_music","Apple Music"],["netflix","Netflix"],
  ["prime_video","Prime Video"],["jiohotstar","JioHotstar"],["twitch","Twitch"],
  ["disney_plus","Disney+"],["crunchyroll","Crunchyroll"],["plex","Plex"],
  ["soundcloud","SoundCloud"],["tidal","TIDAL"],["vlc","VLC"],["other_media","Other Media"]
];
let current = null;
const el = id => document.getElementById(id);
if (localStorage.getItem("feather_onboard_done") === "1") el("onboard").style.display = "none";
el("dismiss-onboard").addEventListener("click", () => {
  localStorage.setItem("feather_onboard_done", "1");
  el("onboard").style.display = "none";
});
el("reset-app-id").addEventListener("click", () => { el("discord_app_id").value = DEFAULT_APP_ID; });

const pGrid = el("platforms");
PLATFORMS.forEach(([k, label]) => {
  const lbl = document.createElement("label");
  lbl.className = "switch-row";
  lbl.innerHTML = `<span class="switch-label"><strong>${label}</strong></span><span class="switch"><input type="checkbox" id="plat_${k}" /><span class="slider"></span></span>`;
  pGrid.appendChild(lbl);
});

async function load() {
  const res = await fetch("/api/config", { headers: { "X-Feather-Token": TOKEN } });
  current = await res.json();
  el("privacy_mode").checked = !!current.general.privacy_mode;
  el("show_timestamps").checked = !!current.general.show_timestamps;
  el("defer_apps").value = (current.general.defer_apps || []).join(", ");
  el("hide_keywords").value = (current.privacy.hide_keywords || []).join(", ");
  el("discord_app_id").value = current.general.discord_app_id || DEFAULT_APP_ID;
  el("companion_port").value = current.general.companion_port || 46273;
  PLATFORMS.forEach(([k]) => { el("plat_" + k).checked = current.platforms[k] !== false; });
}

el("save").addEventListener("click", async () => {
  if (!current) return;
  const st = el("status");
  st.className = "";
  st.textContent = "Saving…";
  const next = JSON.parse(JSON.stringify(current));
  next.general.privacy_mode = el("privacy_mode").checked;
  next.general.show_timestamps = el("show_timestamps").checked;
  next.general.defer_apps = el("defer_apps").value.split(",").map(s => s.trim()).filter(Boolean);
  next.general.discord_app_id = el("discord_app_id").value.trim() || DEFAULT_APP_ID;
  next.general.companion_port = Math.max(1024, Math.min(65535, Number(el("companion_port").value) || 46273));
  next.privacy.hide_keywords = el("hide_keywords").value.split(",").map(s => s.trim()).filter(Boolean);
  PLATFORMS.forEach(([k]) => { next.platforms[k] = el("plat_" + k).checked; });
  const res = await fetch("/api/config", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Feather-Token": TOKEN },
    body: JSON.stringify(next)
  });
  const data = await res.json();
  if (res.ok) {
    current = data.config;
    st.className = "ok";
    st.textContent = "Saved and applied live.";
  } else {
    st.textContent = data.error || "Could not save settings.";
  }
});

load().catch(() => { el("status").textContent = "Could not load settings."; });
</script>
</body>
</html>
"#;
