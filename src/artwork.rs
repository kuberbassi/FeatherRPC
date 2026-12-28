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

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn build_itunes_search_url(query: &str) -> String {
    let encoded = percent_encode(query);
    format!("https://itunes.apple.com/search?term={encoded}&media=music&entity=song&limit=1")
}

fn upgrade_itunes_artwork(url: &str) -> String {
    if let Some((prefix, file)) = url.rsplit_once('/') {
        let upgraded = file
            .replace("100x100bb", "600x600bb")
            .replace("60x60bb", "600x600bb");
        return format!("{prefix}/{upgraded}");
    }
    url.to_string()
}

fn parse_itunes_artwork_url(root: &Value) -> Option<String> {
    let raw = root
        .pointer("/results/0/artworkUrl100")
        .or_else(|| root.pointer("/results/0/artworkUrl60"))
        .and_then(|v| v.as_str())?
        .trim();

    if !raw.starts_with("https://") || raw.len() > 512 || raw.chars().any(|c| c.is_whitespace()) {
        return None;
    }

    let upgraded = upgrade_itunes_artwork(raw);
    if upgraded.starts_with("https://") && upgraded.len() <= 512 {
        Some(upgraded)
    } else {
        None
    }
}

fn search_itunes(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let url = build_itunes_search_url(trimmed);
    let resp = http_agent()
        .get(&url)
        .set("User-Agent", "FeatherRPC")
        .call()
        .ok()?;
    let root: Value = resp.into_json().ok()?;
    parse_itunes_artwork_url(&root)
}

/// Fetches cover art preferring the iTunes Search API for Apple Music and YouTube Music/YouTube otherwise (cached per track).
pub fn fetch_album_art_for_platform(platform: &str, title: &str, artist: &str) -> Option<String> {
    let is_apple = platform == "Apple Music";
    let key = if is_apple {
        format!("apple||{title}||{artist}")
    } else {
        format!("{title}||{artist}")
    };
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
    } else if title.is_empty() {
        artist.to_string()
    } else {
        format!("{artist} {title}")
    };

    let art = if is_apple {
        search_itunes(&query)
            .or_else(|| search_yt_music(&query))
            .or_else(|| search_youtube_web(&query))
    } else {
        search_yt_music(&query)
            .or_else(|| search_youtube_web(&query))
            .or_else(|| search_itunes(&query))
    };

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

/// Fetches cover art using YouTube Music API first, then YouTube API, then iTunes Search API (cached per track).
#[cfg(test)]
pub fn fetch_album_art(title: &str, artist: &str) -> Option<String> {
    fetch_album_art_for_platform("", title, artist)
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

    #[test]
    fn encodes_itunes_search_url_safely() {
        let url = build_itunes_search_url("The Weeknd & Ariana Grande Save Your Tears");
        assert_eq!(
            url,
            "https://itunes.apple.com/search?term=The%20Weeknd%20%26%20Ariana%20Grande%20Save%20Your%20Tears&media=music&entity=song&limit=1"
        );
        let unicode_url = build_itunes_search_url("She Doesn’t Mind");
        assert!(unicode_url.starts_with("https://itunes.apple.com/search?term="));
        assert!(!unicode_url.contains(' '));
        assert!(unicode_url.contains("%E2%80%99"));
    }

    #[test]
    fn parses_and_upgrades_itunes_artwork_https_only() {
        let valid = json!({
            "resultCount": 1,
            "results": [{
                "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/Music115/v4/aa/bb/cc/source/100x100bb.jpg"
            }]
        });
        assert_eq!(
            parse_itunes_artwork_url(&valid).as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/Music115/v4/aa/bb/cc/source/600x600bb.jpg")
        );

        let fallback_60 = json!({
            "resultCount": 1,
            "results": [{
                "artworkUrl60": "https://is2-ssl.mzstatic.com/image/thumb/Music/60x60bb.png"
            }]
        });
        assert_eq!(
            parse_itunes_artwork_url(&fallback_60).as_deref(),
            Some("https://is2-ssl.mzstatic.com/image/thumb/Music/600x600bb.png")
        );

        let insecure = json!({
            "resultCount": 1,
            "results": [{
                "artworkUrl100": "http://is1-ssl.mzstatic.com/image/thumb/Music/100x100bb.jpg"
            }]
        });
        assert_eq!(parse_itunes_artwork_url(&insecure), None);

        let empty = json!({ "resultCount": 0, "results": [] });
        assert_eq!(parse_itunes_artwork_url(&empty), None);

        let whitespace = json!({
            "resultCount": 1,
            "results": [{
                "artworkUrl100": "https://example.com/bad url/100x100bb.jpg"
            }]
        });
        assert_eq!(parse_itunes_artwork_url(&whitespace), None);
    }

    #[test]
    fn upgrades_only_filename_segment_for_itunes_artwork() {
        let url = "https://is1-ssl.mzstatic.com/image/100x100bb/nested/100x100bb.jpg";
        assert_eq!(
            upgrade_itunes_artwork(url),
            "https://is1-ssl.mzstatic.com/image/100x100bb/nested/600x600bb.jpg"
        );
    }
}
