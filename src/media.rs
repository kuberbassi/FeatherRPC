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

fn detect_platform(app_id: &str, title: &str, artist: &str, album: &str) -> (&'static str, &'static str) {
    let app = app_id.to_lowercase();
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
    } else {
        ("other_media", "Music")
    }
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
        "netflix" => cfg.platforms.netflix,
        "prime_video" => cfg.platforms.prime_video,
        "jiohotstar" => cfg.platforms.jiohotstar,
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

    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();

    if title.is_empty() && artist.is_empty() {
        return MediaState::Idle;
    }

    let check_text = format!("{} {}", title.to_lowercase(), artist.to_lowercase());
    for kw in &cfg.privacy.hide_keywords {
        if !kw.is_empty() && check_text.contains(&kw.to_lowercase()) {
            return MediaState::Hidden("Keyword Filter");
        }
    }

    let (platform_key, platform_label) = detect_platform(&app_id, &title, &artist, &album);
    if !is_platform_enabled(cfg, platform_key) {
        return MediaState::Hidden("Platform Disabled");
    }

    let details = if title.is_empty() {
        platform_label.to_string()
    } else {
        title.clone()
    };

    let state = if !artist.is_empty() {
        artist.clone()
    } else if !album.is_empty() {
        album.clone()
    } else {
        platform_label.to_string()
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
            let last_updated_unix = tl.LastUpdatedTime().ok().and_then(|dt| {
                // Windows FILETIME (100ns since 1601-01-01) -> Unix seconds; ignore unset timestamps.
                let secs = dt.UniversalTime / 10_000_000;
                (secs >= 11_644_473_600).then_some((secs - 11_644_473_600) as u64)
            });
            let now_unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let live_pos = match (pos, last_updated_unix) {
                (Some(p), Some(lu)) if now_unix >= lu => Some(p + (now_unix - lu)),
                _ => pos,
            };
            (live_pos, end.filter(|&e| e > 0))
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
        assert_eq!(
            detect_platform("chrome.exe", "Naruto Episode 141", "Naruto", ""),
            ("other_media", "Music")
        );
    }
}
