#![windows_subsystem = "windows"]

mod artwork;
mod companion;
mod config;
mod discord;
mod media;
mod startup;
mod updater;

use companion::{start_server, SharedCompanion};
use config::{load_or_init, reset_to_defaults, save, Config};
use discord::DiscordIpc;
use media::{poll_media, MediaState};
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tray_icon::{Icon, TrayIconBuilder};
use updater::{check_for_updates, UpdateStatus, CURRENT_VERSION};
use windows::core::PCSTR;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, WM_QUIT,
};

const REPO_URL: &str = "https://github.com/kuberbassi/FeatherRPC";

fn enable_dark_mode() {
    unsafe {
        if let Ok(uxtheme) = LoadLibraryA(PCSTR(c"uxtheme.dll".as_ptr() as *const u8)) {
            // Ordinal 135: SetPreferredAppMode(AllowDark = 1, ForceDark = 2)
            if let Some(set_mode) = GetProcAddress(uxtheme, PCSTR(135usize as *const u8)) {
                let func: extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
                func(2);
            }
            // Ordinal 136: FlushMenuThemes()
            if let Some(flush) = GetProcAddress(uxtheme, PCSTR(136usize as *const u8)) {
                let func: extern "system" fn() = std::mem::transmute(flush);
                func();
            }
        }
    }
}

fn load_tray_icon() -> Icon {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes)
        .expect("Failed to decode embedded icon.png")
        .into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).expect("Failed to create tray icon")
}

fn kill_existing_instances() {
    use std::os::windows::process::CommandExt;
    let pid = std::process::id();
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/FI", &format!("PID ne {pid}"), "/IM", "feather-rpc.exe"])
        .creation_flags(0x08000000)
        .output();
}

fn main() {
    kill_existing_instances();
    enable_dark_mode();
    let (initial_cfg, _warn) = load_or_init();
    let cfg = Arc::new(Mutex::new(initial_cfg));

    // Build tray menu
    let menu = Menu::new();
    let status_item = MenuItem::new(format!("FeatherRPC v{CURRENT_VERSION}"), false, None);

    let (privacy_checked, ts_checked, ytm, nf, pv, jh, om) = {
        let c = cfg.lock().unwrap();
        (
            c.general.privacy_mode,
            c.general.show_timestamps,
            c.platforms.youtube_music,
            c.platforms.netflix,
            c.platforms.prime_video,
            c.platforms.jiohotstar,
            c.platforms.other_media,
        )
    };

    let privacy_item = CheckMenuItem::new("Privacy Mode", true, privacy_checked, None);
    let timestamps_item = CheckMenuItem::new("Show Timestamps", true, ts_checked, None);
    let startup_item = CheckMenuItem::new("Run on Startup", true, startup::is_enabled(), None);

    let platforms_menu = Submenu::new("Platforms", true);
    let ytm_item = CheckMenuItem::new("YouTube Music", true, ytm, None);
    let nf_item = CheckMenuItem::new("Netflix", true, nf, None);
    let pv_item = CheckMenuItem::new("Prime Video", true, pv, None);
    let jh_item = CheckMenuItem::new("JioHotstar", true, jh, None);
    let om_item = CheckMenuItem::new("Other Media", true, om, None);
    let _ = platforms_menu.append_items(&[&ytm_item, &nf_item, &pv_item, &jh_item, &om_item]);

    let config_menu = Submenu::new("Config", true);
    let open_cfg_item = MenuItem::new("Open config.toml", true, None);
    let reload_cfg_item = MenuItem::new("Reload Config", true, None);
    let reset_cfg_item = MenuItem::new("Reset to Defaults", true, None);
    let _ = config_menu.append_items(&[&open_cfg_item, &reload_cfg_item, &reset_cfg_item]);

    let update_item = MenuItem::new("Check for Updates", true, None);
    let github_item = MenuItem::new("GitHub / Support", true, None);
    let quit_item = MenuItem::new("Quit", true, None);

    let _ = menu.append_items(&[
        &status_item,
        &PredefinedMenuItem::separator(),
        &privacy_item,
        &timestamps_item,
        &startup_item,
        &platforms_menu,
        &config_menu,
        &PredefinedMenuItem::separator(),
        &update_item,
        &github_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);

    let _tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("FeatherRPC - Lightweight Discord Rich Presence")
        .with_icon(load_tray_icon())
        .build()
        .expect("Failed to create tray icon");

    // Start local Browser Companion HTTP server (127.0.0.1:46273)
    let shared_companion: SharedCompanion = Arc::new(Mutex::new(None));
    start_server(Arc::clone(&shared_companion));

    // Background media + Discord RPC loop
    let running = Arc::new(AtomicBool::new(true));
    let bg_running = Arc::clone(&running);
    let bg_cfg = Arc::clone(&cfg);
    let bg_companion = Arc::clone(&shared_companion);
    let bg_handle = std::thread::spawn(move || {
        let app_id = bg_cfg.lock().unwrap().general.discord_app_id.clone();
        let mut ipc = DiscordIpc::new(app_id);
        let mut last_state = MediaState::Idle;
        let mut track_start_ts: Option<u64> = None;

        while bg_running.load(Ordering::Relaxed) {
            let snapshot: Config = bg_cfg.lock().unwrap().clone();
            ipc.set_app_id(snapshot.general.discord_app_id.clone());

            // Prefer fresh Browser Companion data (within 5s) if available
            let companion_override = {
                let guard = bg_companion.lock().unwrap();
                guard.as_ref().and_then(|st| {
                    if st.updated_at.elapsed() < Duration::from_secs(5) && st.data.is_playing {
                        Some(st.data.clone())
                    } else {
                        None
                    }
                })
            };

            if let Some(comp) = companion_override {
                let platform_enabled = match comp.platform.as_str() {
                    "YouTube Music" => snapshot.platforms.youtube_music,
                    "Netflix" => snapshot.platforms.netflix,
                    "Prime Video" => snapshot.platforms.prime_video,
                    "JioHotstar" => snapshot.platforms.jiohotstar,
                    _ => snapshot.platforms.other_media,
                };
                let combined_lower =
                    format!("{} {}", comp.title.to_lowercase(), comp.subtitle.to_lowercase());
                let keyword_hidden = snapshot
                    .privacy
                    .hide_keywords
                    .iter()
                    .any(|kw| !kw.is_empty() && combined_lower.contains(&kw.to_lowercase()));

                if !snapshot.general.privacy_mode && platform_enabled && !keyword_hidden {
                    let custom_id = match comp.platform.as_str() {
                        "YouTube Music" => &snapshot.app_ids.youtube_music,
                        "Netflix" => &snapshot.app_ids.netflix,
                        "Prime Video" => &snapshot.app_ids.prime_video,
                        "JioHotstar" => &snapshot.app_ids.jiohotstar,
                        _ => "",
                    };
                    let target_app_id = if custom_id.is_empty() {
                        snapshot.general.discord_app_id.clone()
                    } else {
                        custom_id.to_string()
                    };
                    ipc.set_app_id(target_app_id);

                    let activity_type = if matches!(
                        comp.platform.as_str(),
                        "Netflix" | "Prime Video" | "JioHotstar"
                    ) {
                        3
                    } else {
                        2
                    };
                    let now_secs = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs());
                    let (start_ts, end_ts) = if snapshot.general.show_timestamps {
                        if let (Some(now), Some(pos), Some(dur)) =
                            (now_secs, comp.position_secs, comp.duration_secs)
                        {
                            let start = now.saturating_sub(pos);
                            (Some(start), Some(start + dur))
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    };
                    let icon_url = artwork::platform_icon_url(&comp.platform);
                    let fallback_art = if comp.artwork_url.is_none() && activity_type == 2 {
                        let artist_hint = comp.subtitle.split('•').next().unwrap_or(&comp.subtitle).trim();
                        artwork::fetch_album_art(&comp.title, artist_hint)
                    } else {
                        None
                    };
                    let large_img = comp
                        .artwork_url
                        .as_deref()
                        .or(fallback_art.as_deref())
                        .unwrap_or(artwork::FALLBACK_COVER_URL);
                    let btn_label = if activity_type == 3 {
                        format!("Watch on {}", comp.platform)
                    } else {
                        "Listen Along".to_string()
                    };
                    let btn = comp.url.as_deref().map(|u| (btn_label.as_str(), u));
                    ipc.set_activity(
                        &comp.title,
                        &comp.subtitle,
                        activity_type,
                        Some(large_img),
                        Some(&comp.platform),
                        Some(icon_url),
                        Some(&comp.platform),
                        start_ts,
                        end_ts,
                        btn,
                    );
                    last_state = MediaState::Idle;
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                } else {
                    ipc.clear_activity();
                    last_state = MediaState::Idle;
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }

            let current = poll_media(&snapshot);
            match &current {
                MediaState::Playing {
                    platform_key,
                    platform,
                    title,
                    artist,
                    details,
                    state,
                    activity_type,
                    position_secs,
                    duration_secs,
                } => {
                    let custom_id = match *platform_key {
                        "youtube_music" => &snapshot.app_ids.youtube_music,
                        "netflix" => &snapshot.app_ids.netflix,
                        "prime_video" => &snapshot.app_ids.prime_video,
                        "jiohotstar" => &snapshot.app_ids.jiohotstar,
                        _ => "",
                    };
                    let target_app_id = if custom_id.is_empty() {
                        snapshot.general.discord_app_id.clone()
                    } else {
                        custom_id.to_string()
                    };
                    ipc.set_app_id(target_app_id);

                    let now_secs = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs());

                    let (start_ts, end_ts) = if snapshot.general.show_timestamps {
                        if let (Some(now), Some(pos), Some(dur)) =
                            (now_secs, *position_secs, *duration_secs)
                        {
                            let start = now.saturating_sub(pos);
                            (Some(start), Some(start + dur))
                        } else {
                            if current != last_state {
                                track_start_ts = now_secs;
                            }
                            (track_start_ts, None)
                        }
                    } else {
                        (None, None)
                    };

                    let art_url = if *activity_type == 2 {
                        artwork::fetch_album_art(title, artist)
                    } else {
                        None
                    };
                    let icon_url = artwork::platform_icon_url(platform);
                    let large_img = art_url.as_deref().unwrap_or(artwork::FALLBACK_COVER_URL);
                    let search_url = if *activity_type == 2 {
                        let q: String = format!("{artist} {title}")
                            .chars()
                            .map(|c| if c.is_ascii_alphanumeric() { c } else { '+' })
                            .collect();
                        Some(format!("https://music.youtube.com/search?q={q}"))
                    } else {
                        None
                    };
                    let btn = search_url.as_deref().map(|u| ("Listen on YT Music", u));
                    ipc.set_activity(
                        details,
                        state,
                        *activity_type,
                        Some(large_img),
                        Some(platform),
                        Some(icon_url),
                        Some(platform),
                        start_ts,
                        end_ts,
                        btn,
                    );
                }
                MediaState::Hidden(_) | MediaState::Idle => {
                    if matches!(last_state, MediaState::Playing { .. }) {
                        ipc.clear_activity();
                        track_start_ts = None;
                    }
                }
            }
            last_state = current;
            std::thread::sleep(Duration::from_millis(500));
        }
        ipc.clear_activity();
    });

    // Startup update check
    let (update_tx, update_rx) = mpsc::channel::<String>();
    let startup_repo = {
        let c = cfg.lock().unwrap();
        if c.updater.check_on_startup {
            Some(c.updater.repo.clone())
        } else {
            None
        }
    };
    if let Some(repo) = startup_repo {
        std::thread::spawn(move || {
            if let UpdateStatus::Available { version, .. } = check_for_updates(&repo) {
                let _ = update_tx.send(version);
            }
        });
    }

    // Main Win32 + tray menu event loop
    let rx = MenuEvent::receiver();
    unsafe {
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    running.store(false, Ordering::Relaxed);
                    let _ = bg_handle.join();
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if let Ok(version) = update_rx.try_recv() {
                update_item.set_text(format!("Update Available (v{version})"));
            }

            while let Ok(event) = rx.try_recv() {
                let id = event.id;
                if id == quit_item.id() {
                    running.store(false, Ordering::Relaxed);
                    let _ = bg_handle.join();
                    return;
                } else if id == github_item.id() {
                    let _ = open::that(REPO_URL);
                } else if id == open_cfg_item.id() {
                    let _ = open::that(config::config_path());
                } else if id == reload_cfg_item.id() {
                    let (new_cfg, _) = load_or_init();
                    privacy_item.set_checked(new_cfg.general.privacy_mode);
                    timestamps_item.set_checked(new_cfg.general.show_timestamps);
                    ytm_item.set_checked(new_cfg.platforms.youtube_music);
                    nf_item.set_checked(new_cfg.platforms.netflix);
                    pv_item.set_checked(new_cfg.platforms.prime_video);
                    jh_item.set_checked(new_cfg.platforms.jiohotstar);
                    om_item.set_checked(new_cfg.platforms.other_media);
                    *cfg.lock().unwrap() = new_cfg;
                } else if id == reset_cfg_item.id() {
                    if let Ok(new_cfg) = reset_to_defaults() {
                        privacy_item.set_checked(new_cfg.general.privacy_mode);
                        timestamps_item.set_checked(new_cfg.general.show_timestamps);
                        ytm_item.set_checked(new_cfg.platforms.youtube_music);
                        nf_item.set_checked(new_cfg.platforms.netflix);
                        pv_item.set_checked(new_cfg.platforms.prime_video);
                        jh_item.set_checked(new_cfg.platforms.jiohotstar);
                        om_item.set_checked(new_cfg.platforms.other_media);
                        *cfg.lock().unwrap() = new_cfg;
                    }
                } else if id == update_item.id() {
                    let repo = cfg.lock().unwrap().updater.repo.clone();
                    match check_for_updates(&repo) {
                        UpdateStatus::Available { url, version } => {
                            update_item.set_text(format!("Update Available (v{version})"));
                            let _ = open::that(url);
                        }
                        UpdateStatus::UpToDate => {
                            update_item.set_text("Up to Date");
                        }
                        UpdateStatus::Error => {
                            update_item.set_text("Update Check Failed");
                        }
                    }
                } else {
                    let mut c = cfg.lock().unwrap();
                    if id == privacy_item.id() {
                        c.general.privacy_mode = privacy_item.is_checked();
                    } else if id == timestamps_item.id() {
                        c.general.show_timestamps = timestamps_item.is_checked();
                    } else if id == startup_item.id() {
                        startup::set_enabled(startup_item.is_checked());
                    } else if id == ytm_item.id() {
                        c.platforms.youtube_music = ytm_item.is_checked();
                    } else if id == nf_item.id() {
                        c.platforms.netflix = nf_item.is_checked();
                    } else if id == pv_item.id() {
                        c.platforms.prime_video = pv_item.is_checked();
                    } else if id == jh_item.id() {
                        c.platforms.jiohotstar = jh_item.is_checked();
                    } else if id == om_item.id() {
                        c.platforms.other_media = om_item.is_checked();
                    }
                    let _ = save(&c);
                }
            }

            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
