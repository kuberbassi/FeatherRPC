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
    Deferred(String),
    Hidden(&'static str),
    Idle,
}

fn detect_platform(app_id: &str, title: &str, artist: &str) -> (&'static str, &'static str) {
    let app = app_id.to_lowercase();
    let combined = format!("{app} {} {}", title.to_lowercase(), artist.to_lowercase());

    if combined.contains("youtube music") || combined.contains("music.youtube") {
        ("youtube_music", "YouTube Music")
    } else if combined.contains("netflix") {
        ("netflix", "Netflix")
    } else if combined.contains("prime video") || combined.contains("primevideo") || combined.contains("amazon") {
        ("prime_video", "Prime Video")
    } else if combined.contains("jiohotstar") || combined.contains("hotstar") {
        ("jiohotstar", "JioHotstar")
    } else {
        ("other_media", "Media")
    }
}

fn is_platform_enabled(cfg: &Config, key: &str) -> bool {
    match key {
        "youtube_music" => cfg.platforms.youtube_music,
        "netflix" => cfg.platforms.netflix,
        "prime_video" => cfg.platforms.prime_video,
        "jiohotstar" => cfg.platforms.jiohotstar,
        _ => cfg.platforms.other_media,
    }
}

pub fn poll_media(cfg: &Config) -> MediaState {
    if cfg.general.privacy_mode {
        return MediaState::Hidden("Privacy Mode");
    }

    let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return MediaState::Idle;
    };
    let Ok(manager) = op.get() else {
        return MediaState::Idle;
    };
    let Ok(sessions) = manager.GetSessions() else {
        return MediaState::Idle;
    };

    let mut active_session = None;
    for session in sessions {
        if let Ok(playback) = session.GetPlaybackInfo() {
            if let Ok(status) = playback.PlaybackStatus() {
                if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                    active_session = Some(session);
                    break;
                }
            }
        }
    }

    let Some(session) = active_session else {
        return MediaState::Idle;
    };

    let app_id = session
        .SourceAppUserModelId()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let app_lower = app_id.to_lowercase();

    for deferred in &cfg.general.defer_apps {
        if !deferred.is_empty() && app_lower.contains(&deferred.to_lowercase()) {
            return MediaState::Deferred(deferred.clone());
        }
    }

    let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
        return MediaState::Idle;
    };
    let Ok(props) = props_op.get() else {
        return MediaState::Idle;
    };

    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();

    if title.is_empty() && artist.is_empty() {
        return MediaState::Idle;
    }

    let check_text = format!("{} {}", title.to_lowercase(), artist.to_lowercase());
    for kw in &cfg.privacy.hide_keywords {
        if !kw.is_empty() && check_text.contains(&kw.to_lowercase()) {
            return MediaState::Hidden("Keyword Filter");
        }
    }

    let (platform_key, platform_label) = detect_platform(&app_id, &title, &artist);
    if !is_platform_enabled(cfg, platform_key) {
        return MediaState::Hidden("Platform Disabled");
    }

    let details = if title.is_empty() {
        platform_label.to_string()
    } else {
        title.clone()
    };

    let state = if artist.is_empty() {
        format!("on {platform_label}")
    } else {
        format!("{artist} • {platform_label}")
    };

    let activity_type = match platform_key {
        "netflix" | "prime_video" | "jiohotstar" => 3, // Watching
        _ => 2,                                        // Listening
    };

    let (position_secs, duration_secs) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let pos = tl.Position().ok().map(|t| (t.Duration / 10_000_000).max(0) as u64);
            let end = tl.EndTime().ok().map(|t| (t.Duration / 10_000_000).max(0) as u64);
            (pos, end.filter(|&e| e > 0))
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
