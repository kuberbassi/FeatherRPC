use std::collections::HashMap;
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

pub const FALLBACK_COVER_URL: &str =
    "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/logo.png";

fn extract_video_id(html: &str) -> Option<String> {
    let mut search_from = 0;
    while let Some(idx) = html[search_from..].find("\"videoId\":\"") {
        let start = search_from + idx + 11;
        let rest = &html[start..];
        if let Some(end) = rest.find('"') {
            let vid = &rest[..end];
            if vid.len() == 11
                && vid
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Some(vid.to_string());
            }
            search_from = start + end;
        } else {
            break;
        }
    }
    None
}

fn search_youtube(url: &str) -> Option<String> {
    let resp = ureq::get(url)
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
        .ok()?;
    let html = resp.into_string().ok()?;
    let vid = extract_video_id(&html)?;

    // maxresdefault.jpg (1280x720) and mqdefault.jpg (320x180) are 16:9 with zero black letterbox bars
    let maxres = format!("https://i.ytimg.com/vi/{vid}/maxresdefault.jpg");
    if ureq::head(&maxres).call().is_ok() {
        Some(maxres)
    } else {
        Some(format!("https://i.ytimg.com/vi/{vid}/mqdefault.jpg"))
    }
}

/// Fetches cover art using YouTube Music first, then YouTube (cached per track).
pub fn fetch_album_art(title: &str, artist: &str) -> Option<String> {
    let key = format!("{title}||{artist}");
    {
        let guard = CACHE.lock().unwrap();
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

    let encoded: String = query
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '+' })
        .collect();

    // 1. Try YouTube Music first, then regular YouTube
    let ytm_url = format!("https://music.youtube.com/search?q={encoded}");
    let yt_url = format!("https://www.youtube.com/results?search_query={encoded}");
    let art = search_youtube(&ytm_url).or_else(|| search_youtube(&yt_url));

    let mut guard = CACHE.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() > 200 {
        map.clear();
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
