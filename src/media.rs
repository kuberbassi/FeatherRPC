use crate::config::Config;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaState {
    Playing {
        platform_key: &'static str,
        platform: &'static str,
        title: String,
        artist: String,
        details: String,
        state: String,
        activity_type: u8,
        position_secs: Option<u64>,
        duration_secs: Option<u64>,
    },
    Hidden(&'static str),
    Idle,
}

fn is_apple_music_app_id(app_id: &str) -> bool {
    let app = app_id.to_lowercase();
    app.contains("appleinc.applemusicwin")
        || app.contains("applemusic.exe")
        || app.contains("applemusic")
        || app.contains("apple music")
        || app.contains("appleinc.itunes")
        || app.contains("itunes.exe")
        || app == "itunes"
        || app.ends_with("!itunes")
}

fn detect_platform(app_id: &str, title: &str, artist: &str, album: &str) -> (&'static str, &'static str) {
    let app = app_id.to_lowercase();

    // Check explicit desktop app IDs first so song titles like "Amazon" or "Netflix" aren't misclassified.
    if is_apple_music_app_id(&app) {
        return ("apple_music", "Apple Music");
    }
    if app.contains("youtube music") || app.contains("music.youtube") {
        return ("youtube_music", "YouTube Music");
    }
    if app.contains("amazonmusic") || app.contains("amazon music") {
        return ("other_media", "Amazon Music");
    }
    if app.contains("spotify") {
        return ("other_media", "Spotify");
    }
    if app.contains("tidal") {
        return ("tidal", "TIDAL");
    }
    if app.contains("videolan.vlc") || app.contains("vlc.exe") || app == "vlc" || app.ends_with("!vlc") {
        return ("vlc", "VLC");
    }
    if app.contains("plex") {
        return ("plex", "Plex");
    }
    if app.contains("soundcloud") {
        return ("soundcloud", "SoundCloud");
    }
    if app.contains("crunchyroll") {
        return ("crunchyroll", "Crunchyroll");
    }
    if app.contains("disneyplus") || app.contains("disney+") || app.contains("disney plus") {
        return ("disney_plus", "Disney+");
    }
    if app.contains("twitch") {
        return ("twitch", "Twitch");
    }

    let combined = format!(
        "{app} {} {} {}",
        title.to_lowercase(),
        artist.to_lowercase(),
        album.to_lowercase()
    );

    if combined.contains("youtube music") || combined.contains("music.youtube") {
        ("youtube_music", "YouTube Music")
    } else if combined.contains("netflix") {
        ("netflix", "Netflix")
    } else if combined.contains("prime video")
        || combined.contains("primevideo")
        || combined.contains("amazon")
    {
        ("prime_video", "Prime Video")
    } else if combined.contains("jiohotstar") || combined.contains("hotstar") {
        ("jiohotstar", "JioHotstar")
    } else if combined.contains("twitch") {
        ("twitch", "Twitch")
    } else if combined.contains("disney+") || combined.contains("disney plus") {
        ("disney_plus", "Disney+")
    } else if combined.contains("crunchyroll") {
        ("crunchyroll", "Crunchyroll")
    } else if combined.contains("soundcloud") {
        ("soundcloud", "SoundCloud")
    } else {
        ("other_media", "Music")
    }
}

fn split_artist_album(raw: &str) -> Option<(String, String)> {
    for sep in [" — ", " – "] {
        if let Some((left, right)) = raw.split_once(sep) {
            let artist = left.trim();
            let album = right.trim();
            if !artist.is_empty() && !album.is_empty() {
                return Some((artist.to_string(), album.to_string()));
            }
        }
    }
    None
}

fn clean_field(raw: &str) -> String {
    raw.replace('\u{00A0}', " ").trim().to_string()
}

fn normalize_track_metadata(
    platform_key: &str,
    raw_title: &str,
    raw_artist: &str,
    raw_album: &str,
    raw_subtitle: &str,
    raw_album_artist: &str,
) -> (String, String, String) {
    let title = clean_field(raw_title);
    let mut artist = clean_field(raw_artist);
    let mut album = clean_field(raw_album);
    let subtitle = clean_field(raw_subtitle);
    let album_artist = clean_field(raw_album_artist);

    if artist.is_empty() && !subtitle.is_empty() {
        artist = subtitle;
    } else if artist.is_empty() && !album_artist.is_empty() {
        artist = album_artist;
    }

    if platform_key == "apple_music" {
        if let Some((parsed_artist, parsed_album)) = split_artist_album(&artist) {
            artist = parsed_artist;
            if album.is_empty() {
                album = parsed_album;
            }
        }
    }

    (title, artist, album)
}

fn format_display_state(
    platform_key: &str,
    platform_label: &str,
    title: &str,
    artist: &str,
    album: &str,
) -> String {
    if platform_key == "apple_music"
        && !artist.is_empty()
        && !album.is_empty()
        && !album.eq_ignore_ascii_case(title)
        && !album.eq_ignore_ascii_case(artist)
    {
        format!("{artist} • {album}")
    } else if !artist.is_empty() {
        artist.to_string()
    } else if !album.is_empty() {
        album.to_string()
    } else {
        platform_label.to_string()
    }
}

fn compute_timeline_secs(
    start_100ns: Option<i64>,
    pos_100ns: Option<i64>,
    end_100ns: Option<i64>,
    last_updated_filetime_100ns: Option<i64>,
    now_unix: u64,
) -> (Option<u64>, Option<u64>) {
    let start = start_100ns
        .map(|t| (t / 10_000_000).max(0) as u64)
        .unwrap_or(0);
    let pos = pos_100ns.map(|t| ((t / 10_000_000).max(0) as u64).saturating_sub(start));
    let end = end_100ns
        .map(|t| ((t / 10_000_000).max(0) as u64).saturating_sub(start))
        .filter(|&e| e > 0);
    let last_updated_unix = last_updated_filetime_100ns.and_then(|u| {
        // Windows FILETIME (100ns since 1601-01-01) -> Unix seconds; ignore unset timestamps.
        let secs = u / 10_000_000;
        (secs >= 11_644_473_600).then_some((secs - 11_644_473_600) as u64)
    });
    let live_pos = match (pos, last_updated_unix) {
        (Some(p), Some(lu)) if now_unix >= lu => Some(p.saturating_add(now_unix - lu)),
        _ => pos,
    };
    let clamped_pos = match (live_pos, end) {
        (Some(p), Some(e)) => Some(p.min(e)),
        _ => live_pos,
    };
    (clamped_pos, end)
}

fn is_browser_app_id(app_id: &str) -> bool {
    let app = app_id.to_lowercase();
    [
        "chrome",
        "microsoftedge",
        "msedge",
        "brave",
        "opera",
        "firefox",
        "vivaldi",
    ]
    .iter()
    .any(|browser| app.contains(browser))
}

fn is_platform_enabled(cfg: &Config, key: &str) -> bool {
    match key {
        "youtube_music" => cfg.platforms.youtube_music,
        "apple_music" => cfg.platforms.apple_music,
        "netflix" => cfg.platforms.netflix,
        "prime_video" => cfg.platforms.prime_video,
        "jiohotstar" => cfg.platforms.jiohotstar,
        "twitch" => cfg.platforms.twitch,
        "disney_plus" => cfg.platforms.disney_plus,
        "crunchyroll" => cfg.platforms.crunchyroll,
        "plex" => cfg.platforms.plex,
        "soundcloud" => cfg.platforms.soundcloud,
        "tidal" => cfg.platforms.tidal,
        "vlc" => cfg.platforms.vlc,
        _ => cfg.platforms.other_media,
    }
}

pub fn poll_media(
    cfg: &Config,
    manager_slot: &mut Option<GlobalSystemMediaTransportControlsSessionManager>,
) -> MediaState {
    if cfg.general.privacy_mode {
        return MediaState::Hidden("Privacy Mode");
    }

    if manager_slot.is_none() {
        let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
            return MediaState::Idle;
        };
        let Ok(new_manager) = op.get() else {
            return MediaState::Idle;
        };
        *manager_slot = Some(new_manager);
    }

    let sessions_result = manager_slot
        .as_ref()
        .map(GlobalSystemMediaTransportControlsSessionManager::GetSessions);
    let sessions = match sessions_result {
        Some(Ok(sessions)) => sessions,
        Some(Err(_)) => {
            *manager_slot = None;
            return MediaState::Idle;
        }
        None => return MediaState::Idle,
    };

    let mut active_session = None;
    let mut active_app_id = String::new();
    for session in sessions {
        if let Ok(playback) = session.GetPlaybackInfo() {
            if let Ok(status) = playback.PlaybackStatus() {
                if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                    let app_id = session
                        .SourceAppUserModelId()
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    let app_lower = app_id.to_lowercase();
                    let is_deferred = cfg
                        .general
                        .defer_apps
                        .iter()
                        .any(|d| !d.is_empty() && app_lower.contains(&d.to_lowercase()));
                    if is_deferred || is_browser_app_id(&app_id) {
                        continue;
                    }
                    active_session = Some(session);
                    active_app_id = app_id;
                    break;
                }
            }

        }
    }

    let Some(session) = active_session else {
        return MediaState::Idle;
    };
    let app_id = active_app_id;

    let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
        return MediaState::Idle;
    };
    let Ok(props) = props_op.get() else {
        return MediaState::Idle;
    };

    let raw_title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let raw_artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let raw_album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
    let raw_subtitle = props.Subtitle().map(|s| s.to_string()).unwrap_or_default();
    let raw_album_artist = props.AlbumArtist().map(|s| s.to_string()).unwrap_or_default();

    let (platform_key, platform_label) = detect_platform(&app_id, &raw_title, &raw_artist, &raw_album);
    let (title, artist, album) = normalize_track_metadata(
        platform_key,
        &raw_title,
        &raw_artist,
        &raw_album,
        &raw_subtitle,
        &raw_album_artist,
    );

    if title.is_empty() && artist.is_empty() {
        return MediaState::Idle;
    }

    let check_text = format!(
        "{} {} {}",
        title.to_lowercase(),
        artist.to_lowercase(),
        album.to_lowercase()
    );
    for kw in &cfg.privacy.hide_keywords {
        if !kw.is_empty() && check_text.contains(&kw.to_lowercase()) {
            return MediaState::Hidden("Keyword Filter");
        }
    }

    if !is_platform_enabled(cfg, platform_key) {
        return MediaState::Hidden("Platform Disabled");
    }

    let details = if title.is_empty() {
        platform_label.to_string()
    } else {
        title.clone()
    };

    let state = format_display_state(platform_key, platform_label, &title, &artist, &album);

    let activity_type = match platform_key {
        "netflix" | "prime_video" | "jiohotstar" | "twitch" | "disney_plus" | "crunchyroll"
        | "plex" => 3, // Watching
        _ => 2, // Listening
    };

    let (position_secs, duration_secs) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let start = tl.StartTime().ok().map(|t| t.Duration);
            let pos = tl.Position().ok().map(|t| t.Duration);
            let end = tl.EndTime().ok().map(|t| t.Duration);
            let last_updated = tl.LastUpdatedTime().ok().map(|dt| dt.UniversalTime);
            let now_unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            compute_timeline_secs(start, pos, end, last_updated, now_unix)
        })
        .unwrap_or((None, None));

    MediaState::Playing {
        platform_key,
        platform: platform_label,
        title,
        artist,
        details,
        state,
        activity_type,
        position_secs,
        duration_secs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_browser_media_sessions() {
        for app_id in [
            "chrome.exe",
            "Microsoft.MicrosoftEdge",
            "msedge.exe",
            "Brave",
            "Firefox",
        ] {
            assert!(is_browser_app_id(app_id), "Expected browser app ID: {app_id}");
        }
        assert!(!is_browser_app_id("Crunchyroll"));
        assert!(!is_browser_app_id("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"));
        assert_eq!(
            detect_platform("chrome.exe", "Naruto Episode 141", "Naruto", ""),
            ("other_media", "Music")
        );
    }

    #[test]
    fn detects_apple_music_and_itunes_sessions() {
        for app_id in [
            "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
            "AppleMusic.exe",
            "C:\\Program Files\\Apple Music\\AppleMusic.exe",
            "AppleInc.iTunes_nzyj5cx40ttqa!iTunes",
            "iTunes.exe",
            "itunes",
        ] {
            assert_eq!(
                detect_platform(app_id, "Blinding Lights", "The Weeknd", "After Hours"),
                ("apple_music", "Apple Music"),
                "Expected Apple Music for app_id: {app_id}"
            );
        }

        // Song titles mentioning Netflix/Amazon in Apple Music must stay Apple Music.
        assert_eq!(
            detect_platform(
                "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
                "Amazon",
                "Artist",
                "Album"
            ),
            ("apple_music", "Apple Music")
        );
        assert_eq!(
            detect_platform(
                "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
                "Netflix & Chill",
                "Artist",
                "Album"
            ),
            ("apple_music", "Apple Music")
        );
    }

    #[test]
    fn detects_other_desktop_media_apps_cleanly() {
        assert_eq!(
            detect_platform("music.youtube.com-12345!App", "Song", "Artist", ""),
            ("youtube_music", "YouTube Music")
        );
        assert_eq!(
            detect_platform("AmazonMusic.exe", "Song", "Artist", ""),
            ("other_media", "Amazon Music")
        );
        assert_eq!(
            detect_platform("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Song", "Artist", ""),
            ("other_media", "Spotify")
        );
        assert_eq!(
            detect_platform("VideoLAN.VLC_paz6r1rewnh0a!App", "Track", "Band", ""),
            ("vlc", "VLC")
        );
        assert_eq!(
            detect_platform("TIDALMusicAS.TIDAL_abc!App", "Track", "Band", ""),
            ("tidal", "TIDAL")
        );
        assert_eq!(
            detect_platform("Netflix.exe", "Show", "", ""),
            ("netflix", "Netflix")
        );
    }

    #[test]
    fn normalizes_apple_music_artist_and_album() {
        let (title, artist, album) = normalize_track_metadata(
            "apple_music",
            "  Blinding Lights\u{00A0}",
            "The Weeknd — After Hours",
            "",
            "",
            "",
        );
        assert_eq!(title, "Blinding Lights");
        assert_eq!(artist, "The Weeknd");
        assert_eq!(album, "After Hours");
        assert_eq!(
            format_display_state("apple_music", "Apple Music", &title, &artist, &album),
            "The Weeknd • After Hours"
        );

        // En-dash packed in subtitle when artist is empty; keep explicit album if present.
        let (title2, artist2, album2) = normalize_track_metadata(
            "apple_music",
            "Starboy",
            "",
            "Starboy (Deluxe)",
            "The Weeknd – Starboy",
            "",
        );
        assert_eq!(title2, "Starboy");
        assert_eq!(artist2, "The Weeknd");
        assert_eq!(album2, "Starboy (Deluxe)");

        // Do not split normal artist names containing ASCII hyphens or without separators.
        let (_, artist3, album3) = normalize_track_metadata(
            "apple_music",
            "Take On Me",
            "a-ha",
            "Hunting High and Low",
            "",
            "",
        );
        assert_eq!(artist3, "a-ha");
        assert_eq!(album3, "Hunting High and Low");

        // Avoid repeating album when it matches title.
        assert_eq!(
            format_display_state("apple_music", "Apple Music", "Starboy", "The Weeknd", "Starboy"),
            "The Weeknd"
        );
    }

    #[test]
    fn computes_and_clamps_smtc_timeline_progress() {
        let unix_epoch_filetime = 11_644_473_600i64 * 10_000_000;
        let last_updated = unix_epoch_filetime + 1_000 * 10_000_000;
        let (pos, dur) = compute_timeline_secs(
            Some(0),
            Some(30 * 10_000_000),
            Some(200 * 10_000_000),
            Some(last_updated),
            1_010,
        );
        assert_eq!((pos, dur), (Some(40), Some(200)));

        // Clamp live position at track end if LastUpdatedTime is stale.
        let (pos_clamped, dur_clamped) = compute_timeline_secs(
            Some(0),
            Some(195 * 10_000_000),
            Some(200 * 10_000_000),
            Some(last_updated),
            1_050,
        );
        assert_eq!((pos_clamped, dur_clamped), (Some(200), Some(200)));

        // Non-zero StartTime offset is subtracted cleanly.
        let (pos_offset, dur_offset) = compute_timeline_secs(
            Some(10 * 10_000_000),
            Some(25 * 10_000_000),
            Some(110 * 10_000_000),
            None,
            1_050,
        );
        assert_eq!((pos_offset, dur_offset), (Some(15), Some(100)));

        // Zero duration yields None so caller can fall back to elapsed time.
        let (pos_zero, dur_zero) = compute_timeline_secs(Some(0), Some(5 * 10_000_000), Some(0), None, 1_050);
        assert_eq!((pos_zero, dur_zero), (Some(5), None));
    }

    #[test]
    fn apple_music_platform_toggle_works() {
        let mut cfg = Config::default();
        assert!(is_platform_enabled(&cfg, "apple_music"));
        cfg.platforms.apple_music = false;
        assert!(!is_platform_enabled(&cfg, "apple_music"));
        assert!(is_platform_enabled(&cfg, "youtube_music"));
        assert!(is_platform_enabled(&cfg, "vlc"));
        cfg.platforms.vlc = false;
        assert!(!is_platform_enabled(&cfg, "vlc"));
        assert!(is_platform_enabled(&cfg, "twitch"));
        cfg.platforms.twitch = false;
        assert!(!is_platform_enabled(&cfg, "twitch"));
    }
}
