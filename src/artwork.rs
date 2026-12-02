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

/// Fetches high-res album artwork URL from iTunes Search API (cached per track).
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

    let url = format!("https://itunes.apple.com/search?term={encoded}&entity=song&limit=1");
    let art = ureq::get(&url)
        .set("User-Agent", "FeatherRPC")
        .call()
        .ok()
        .and_then(|r| r.into_json::<ItunesResponse>().ok())
        .and_then(|res| res.results.into_iter().next())
        .and_then(|t| t.artwork_url100)
        .map(|u| u.replace("100x100bb", "600x600bb"));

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
        "YouTube Music" => "https://upload.wikimedia.org/wikipedia/commons/thumb/6/6a/Youtube_Music_icon.svg/240px-Youtube_Music_icon.svg.png",
        "Netflix" => "https://upload.wikimedia.org/wikipedia/commons/thumb/7/75/Netflix_icon.svg/240px-Netflix_icon.svg.png",
        "Prime Video" => "https://upload.wikimedia.org/wikipedia/commons/thumb/1/11/Amazon_Prime_Video_logo.svg/240px-Amazon_Prime_Video_logo.svg.png",
        "JioHotstar" => "https://upload.wikimedia.org/wikipedia/commons/thumb/1/1e/Disney%2B_Hotstar_logo.svg/240px-Disney%2B_Hotstar_logo.svg.png",
        _ => "https://raw.githubusercontent.com/kuberbassi/FeatherRPC/main/assets/icon.png",
    }
}
