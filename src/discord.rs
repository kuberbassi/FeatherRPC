use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RECONNECT_BACKOFF: Duration = Duration::from_secs(5);

pub struct Activity<'a> {
    pub details: &'a str,
    pub state: &'a str,
    pub activity_type: u8,
    pub large_image: Option<&'a str>,
    pub large_text: Option<&'a str>,
    pub small_image: Option<&'a str>,
    pub small_text: Option<&'a str>,
    pub start_ts: Option<u64>,
    pub end_ts: Option<u64>,
}

pub struct DiscordIpc {
    app_id: String,
    pipe: Option<File>,
    last_connect_attempt: Option<Instant>,
}

impl DiscordIpc {
    pub fn new(app_id: String) -> Self {
        Self {
            app_id,
            pipe: None,
            last_connect_attempt: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.pipe.is_some()
    }

    pub fn set_app_id(&mut self, app_id: String) {
        if self.app_id != app_id {
            self.app_id = app_id;
            self.pipe = None;
            self.last_connect_attempt = None;
        }
    }

    fn connect(&mut self) -> bool {
        if self.pipe.is_some() {
            return true;
        }
        if let Some(last) = self.last_connect_attempt {
            if last.elapsed() < RECONNECT_BACKOFF {
                return false;
            }
        }
        self.last_connect_attempt = Some(Instant::now());

        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path) {
                let handshake = json!({
                    "v": 1,
                    "client_id": self.app_id
                });
                if Self::send_frame(&mut file, 0, &handshake).is_ok()
                    && Self::read_frame(&mut file).is_ok()
                {
                    self.pipe = Some(file);
                    return true;
                }
            }
        }
        false
    }

    fn send_frame(file: &mut File, op: u32, payload: &Value) -> std::io::Result<()> {
        let data = serde_json::to_vec(payload)?;
        let len = data.len() as u32;
        let mut header = [0u8; 8];
        header[0..4].copy_from_slice(&op.to_le_bytes());
        header[4..8].copy_from_slice(&len.to_le_bytes());
        file.write_all(&header)?;
        file.write_all(&data)?;
        file.flush()
    }

    fn read_frame(file: &mut File) -> std::io::Result<Value> {
        let mut header = [0u8; 8];
        file.read_exact(&mut header)?;
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 65536 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Discord IPC frame exceeds maximum allowed size",
            ));
        }
        let mut buf = vec![0u8; len];
        file.read_exact(&mut buf)?;
        serde_json::from_slice(&buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    pub fn set_activity(&mut self, act: Activity<'_>) -> bool {
        if !self.connect() {
            return false;
        }
        let pid = std::process::id();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let mut activity = json!({
            "details": act.details,
            "state": act.state,
            "type": act.activity_type
        });

        let mut assets = serde_json::Map::new();
        if let Some(img) = act.large_image {
            assets.insert("large_image".to_string(), json!(img));
        }
        if let Some(txt) = act.large_text {
            assets.insert("large_text".to_string(), json!(txt));
        }
        if let Some(img) = act.small_image {
            assets.insert("small_image".to_string(), json!(img));
        }
        if let Some(txt) = act.small_text {
            assets.insert("small_text".to_string(), json!(txt));
        }
        if !assets.is_empty() {
            activity["assets"] = Value::Object(assets);
        }

        if let Some(start) = act.start_ts {
            let mut ts = serde_json::Map::new();
            ts.insert("start".to_string(), json!(start));
            if let Some(end) = act.end_ts {
                ts.insert("end".to_string(), json!(end));
            }
            activity["timestamps"] = Value::Object(ts);
        }

        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": activity
            },
            "nonce": nonce.to_string()
        });

        if let Some(file) = self.pipe.as_mut() {
            if Self::send_frame(file, 1, &payload).is_err() || Self::read_frame(file).is_err() {
                self.pipe = None;
                return false;
            }
            return true;
        }
        false
    }

    pub fn clear_activity(&mut self) {
        if self.pipe.is_none() {
            return;
        }
        let pid = std::process::id();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid
            },
            "nonce": nonce.to_string()
        });

        if let Some(file) = self.pipe.as_mut() {
            if Self::send_frame(file, 1, &payload).is_err() || Self::read_frame(file).is_err() {
                self.pipe = None;
            }
        }
    }
}

impl Drop for DiscordIpc {
    fn drop(&mut self) {
        self.clear_activity();
    }
}
