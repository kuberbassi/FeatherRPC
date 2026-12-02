use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

#[derive(Deserialize)]
struct ItunesResponse {
    results: Vec<ItunesTrack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItunesTrack {
    artwork_url100: Option<String>,
}

#[derive(Deserialize)]
struct DeezerResponse {
    data: Vec<DeezerTrack>,
}

#[derive(Deserialize)]
struct DeezerTrack {
    album: Option<DeezerAlbum>,
}

#[derive(Deserialize)]
struct DeezerAlbum {
    cover_big: Option<String>,
}

pub const FALLBACK_COVER_URL: &str =
    "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/logo.png";

/// Fetches high-res album artwork URL from iTunes, falling back to Deezer (cached per track).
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

    let itunes_url = format!("https://itunes.apple.com/search?term={encoded}&entity=song&limit=1");
    let mut art = ureq::get(&itunes_url)
        .set("User-Agent", "FeatherRPC")
        .call()
        .ok()
        .and_then(|r| r.into_json::<ItunesResponse>().ok())
        .and_then(|res| res.results.into_iter().next())
        .and_then(|t| t.artwork_url100)
        .map(|u| u.replace("100x100bb", "600x600bb"));

    if art.is_none() {
        let deezer_url = format!("https://api.deezer.com/search?q={encoded}&limit=1");
        art = ureq::get(&deezer_url)
            .set("User-Agent", "FeatherRPC")
            .call()
            .ok()
            .and_then(|r| r.into_json::<DeezerResponse>().ok())
            .and_then(|res| res.data.into_iter().next())
            .and_then(|t| t.album)
            .and_then(|a| a.cover_big);
    }

    if art.is_none() {
        let yt_url = format!("https://www.youtube.com/results?search_query={encoded}");
        if let Ok(resp) = ureq::get(&yt_url)
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call()
        {
            if let Ok(html) = resp.into_string() {
                if let Some(idx) = html.find("\"videoId\":\"") {
                    let rest = &html[idx + 11..];
                    if let Some(end) = rest.find('"') {
                        let vid = &rest[..end];
                        if vid.len() == 11 {
                            art = Some(format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"));
                        }
                    }
                }
            }
        }
    }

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
