use serde::Deserialize;
use std::io::{Read, Write};
use std::net::TcpListener;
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

pub fn start_server(shared: SharedCompanion, wake: WakeSignal) {
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind("127.0.0.1:46273") else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = stream.set_nodelay(true);
            let mut buf = [0u8; 8192];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);

            // Handle CORS + Private Network Access preflight
            if req.starts_with("OPTIONS ") {
                let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
                continue;
            }

            if req.starts_with("GET /health ") {
                let body = r#"{"ok":true}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                continue;
            }

            if let Some(body_idx) = req.find("\r\n\r\n") {
                if req.starts_with("POST /update ") {
                    let body = req[body_idx + 4..].trim();
                    if let Ok(mut payload) = serde_json::from_str::<CompanionPayload>(body) {
                        // Security: only allow https:// URLs and cap lengths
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
            }

            let resp = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
            let _ = stream.write_all(resp.as_bytes());
        }
    });
}
