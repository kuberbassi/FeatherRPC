use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn http_agent() -> &'static ureq::Agent {
    HTTP_AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(4))
            .timeout(Duration::from_secs(5))
            .build()
    })
}

pub const FALLBACK_COVER_URL: &str =
    "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/logo.png";

fn is_valid_yt_video_id(vid: &str) -> bool {
    vid.len() == 11
        && vid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn upgrade_thumbnail(url: &str) -> String {
    if url.contains("googleusercontent.com") {
        // Upgrade small square thumbnails (=w60-h60-..., =w120-h120-...) to crisp 544x544 square
        if let Some(pos) = url.find("=w") {
            let prefix = &url[..pos];
            return format!("{prefix}=w544-h544-l90-rj");
        }
        return url.to_string();
    }
    if url.contains("i.ytimg.com/vi/") {
        if let Some(start) = url.find("/vi/") {
            let rest = &url[start + 4..];
            if let Some(vid) = rest.split('/').next() {
                if is_valid_yt_video_id(vid) {
                    let maxres = format!("https://i.ytimg.com/vi/{vid}/maxresdefault.jpg");
                    if http_agent().head(&maxres).call().is_ok() {
                        return maxres;
                    }
                    return format!("https://i.ytimg.com/vi/{vid}/mqdefault.jpg");
                }
            }
        }
    }
    url.to_string()
}

fn best_thumb_from_array(thumbs: &Value) -> Option<String> {
    let arr = thumbs.as_array()?;
    arr.last()
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .filter(|u| u.starts_with("https://"))
        .map(upgrade_thumbnail)
}

fn search_yt_music(query: &str) -> Option<String> {
    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20240101.01.00"
            }
        },
        "query": query
    });

    let resp = http_agent()
        .post("https://music.youtube.com/youtubei/v1/search")
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .set("Content-Type", "application/json")
        .send_json(body)
        .ok()?;

    let root: Value = resp.into_json().ok()?;
    let sections = root
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")?
        .as_array()?;

    // 1. Prefer Top Result card (musicCardShelfRenderer)
    for sec in sections {
        if let Some(card) = sec.get("musicCardShelfRenderer") {
            if let Some(thumbs) = card.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails") {
                if let Some(url) = best_thumb_from_array(thumbs) {
                    return Some(url);
                }
            }
        }
    }

    // 2. Fallback to first Song/Video result in musicShelfRenderer
    for sec in sections {
        if let Some(items) = sec.pointer("/musicShelfRenderer/contents").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(thumbs) = item.pointer("/musicResponsiveListItemRenderer/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails") {
                    if let Some(url) = best_thumb_from_array(thumbs) {
                        return Some(url);
                    }
                }
            }
        }
    }

    None
}

fn find_first_video_id(val: &Value) -> Option<String> {
    match val {
        Value::Object(map) => {
            if let Some(vid) = map.get("videoRenderer").and_then(|v| v.get("videoId")).and_then(|v| v.as_str()) {
                if is_valid_yt_video_id(vid) {
                    return Some(vid.to_string());
                }
            }
            for v in map.values() {
                if let Some(found) = find_first_video_id(v) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(find_first_video_id),
        _ => None,
    }
}

fn search_youtube_web(query: &str) -> Option<String> {
    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB",
                "clientVersion": "2.20240101.00.00"
            }
        },
        "query": query
    });

    let resp = http_agent()
        .post("https://www.youtube.com/youtubei/v1/search")
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .set("Content-Type", "application/json")
        .send_json(body)
        .ok()?;

    let root: Value = resp.into_json().ok()?;
    let vid = find_first_video_id(&root)?;
    let maxres = format!("https://i.ytimg.com/vi/{vid}/maxresdefault.jpg");
    if http_agent().head(&maxres).call().is_ok() {
        Some(maxres)
    } else {
        Some(format!("https://i.ytimg.com/vi/{vid}/mqdefault.jpg"))
    }
}

/// Fetches cover art using YouTube Music API first, then YouTube API (cached per track).
pub fn fetch_album_art(title: &str, artist: &str) -> Option<String> {
    let key = format!("{title}||{artist}");
    {
        let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = guard.as_ref() {
            if let Some(cached) = map.get(&key) {
                return cached.clone();
            }
        }
    }

    let query = if artist.is_empty() {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };

    let art = search_yt_music(&query).or_else(|| search_youtube_web(&query));

    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() >= 200 {
        if let Some(evict_key) = map.keys().next().cloned() {
            map.remove(&evict_key);
        }
    }
    map.insert(key, art.clone());
    art
}

pub fn platform_icon_url(platform: &str) -> &'static str {
    match platform {
        "YouTube Music" => "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/platforms/youtube_music.png",
        "Netflix" => "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/platforms/netflix.png",
        "Prime Video" => "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/platforms/prime_video.png",
        "JioHotstar" => "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/platforms/jiohotstar.png",
        _ => "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/icon.png",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_yt_music_cover_lookup() {
        let art = fetch_album_art("She Doesn’t Mind x Danza Kuduro", "Swagy Daggy and Dray Nova");
        assert!(art.is_some(), "Expected artwork URL, got None");
        let url = art.unwrap();
        assert!(url.starts_with("https://"), "Unexpected URL: {url}");
    }
}
