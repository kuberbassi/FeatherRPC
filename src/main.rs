#![windows_subsystem = "windows"]

mod artwork;
mod companion;
mod config;
mod discord;
mod media;
mod startup;
mod updater;

use companion::{notify_wake, start_server, SharedCompanion, WakeSignal};
use config::{load_or_init, reset_to_defaults, save};
use discord::{Activity, DiscordIpc};
use media::{poll_media, MediaState};
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tray_icon::{Icon, TrayIconBuilder};
use updater::{
    check_for_updates, cleanup_old_binary, download_and_apply_update, UpdateInfo, UpdateStatus,
    CURRENT_VERSION,
};
use windows::core::{w, PCSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, SetEvent, SetProcessWorkingSetSize, INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
};

const REPO_URL: &str = "https://github.com/kuberbassi/FeatherRPC";
const PLAYING_POLL_INTERVAL: Duration = Duration::from_secs(2);
const IDLE_POLL_INTERVAL: Duration = Duration::from_secs(4);
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);
const UPDATE_RETRY_INTERVAL: Duration = Duration::from_secs(60);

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

fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Clone, Copy)]
struct UiWake(usize);

impl UiWake {
    fn signal(self) {
        if self.0 != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(self.0 as *mut _));
            }
        }
    }
}

fn other_instance_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let _snap_guard = OwnedHandle(snap);
        let self_pid = std::process::id();
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                if pe.th32ProcessID != self_pid {
                    let len = pe
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(pe.szExeFile.len());
                    let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
                    if name.eq_ignore_ascii_case("feather-rpc.exe") {
                        return true;
                    }
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        false
    }
}

fn ensure_single_instance() -> Option<OwnedHandle> {
    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\FeatherRPC_SingleInstance")).ok();
        let needs_kill = GetLastError() == ERROR_ALREADY_EXISTS || other_instance_running();
        if needs_kill {
            use std::os::windows::process::CommandExt;
            let pid = std::process::id();
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/FI", &format!("PID ne {pid}"), "/IM", "feather-rpc.exe"])
                .creation_flags(0x08000000)
                .output();
        }
        handle.map(OwnedHandle)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct SentActivity {
    app_id: String,
    details: String,
    state: String,
    activity_type: u8,
    large_image: String,
    large_text: String,
    small_image: String,
    small_text: String,
    start_ts: Option<u64>,
    end_ts: Option<u64>,
}

fn ts_close(a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.abs_diff(y) <= 2,
        _ => false,
    }
}

impl SentActivity {
    fn matches_approx(&self, other: &Self) -> bool {
        self.app_id == other.app_id
            && self.details == other.details
            && self.state == other.state
            && self.activity_type == other.activity_type
            && self.large_image == other.large_image
            && self.large_text == other.large_text
            && self.small_image == other.small_image
            && self.small_text == other.small_text
            && ts_close(self.start_ts, other.start_ts)
            && ts_close(self.end_ts, other.end_ts)
    }
}

fn wait_for_next_tick(wake: &WakeSignal, timeout: Duration) {
    let (lock, cvar) = &**wake;
    if let Ok(mut pending) = lock.lock() {
        if !*pending {
            let (mut guard, _) = cvar.wait_timeout(pending, timeout).unwrap_or_else(|e| e.into_inner());
            *guard = false;
        } else {
            *pending = false;
        }
    }
}

enum UpdateMsg {
    Checked { status: UpdateStatus, install_if_available: bool },
    InstallSucceeded,
    InstallFailed(UpdateInfo),
}

fn spawn_install(
    repo: String,
    info: UpdateInfo,
    tx: mpsc::Sender<UpdateMsg>,
    inflight: Arc<AtomicBool>,
    ui_wake: UiWake,
) {
    std::thread::spawn(move || {
        let msg = match download_and_apply_update(&repo, &info) {
            Ok(()) => UpdateMsg::InstallSucceeded,
            Err(_) => UpdateMsg::InstallFailed(info),
        };
        inflight.store(false, Ordering::Relaxed);
        let _ = tx.send(msg);
        ui_wake.signal();
        trim_working_set();
    });
}

fn main() {
    let _instance_mutex = ensure_single_instance();
    cleanup_old_binary();
    startup::init_first_run();
    enable_dark_mode();
    let (initial_cfg, _warn) = load_or_init();
    let cfg = Arc::new(Mutex::new(initial_cfg));
    let cfg_version = Arc::new(AtomicU64::new(1));

    // Build tray menu
    let menu = Menu::new();
    let status_item = MenuItem::new(format!("FeatherRPC v{CURRENT_VERSION}"), false, None);

    let (privacy_checked, ts_checked, ytm, am, nf, pv, jh, om) = {
        let c = cfg.lock().unwrap();
        (
            c.general.privacy_mode,
            c.general.show_timestamps,
            c.platforms.youtube_music,
            c.platforms.apple_music,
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
    let am_item = CheckMenuItem::new("Apple Music", true, am, None);
    let nf_item = CheckMenuItem::new("Netflix", true, nf, None);
    let pv_item = CheckMenuItem::new("Prime Video", true, pv, None);
    let jh_item = CheckMenuItem::new("JioHotstar", true, jh, None);
    let om_item = CheckMenuItem::new("Other Media", true, om, None);
    let _ = platforms_menu.append_items(&[&ytm_item, &am_item, &nf_item, &pv_item, &jh_item, &om_item]);

    let config_menu = Submenu::new("Config", true);
    let open_settings_item = MenuItem::new("Open Settings…", true, None);
    let open_cfg_item = MenuItem::new("Open config.toml", true, None);
    let reload_cfg_item = MenuItem::new("Reload Config", true, None);
    let reset_cfg_item = MenuItem::new("Reset to Defaults", true, None);
    let _ = config_menu.append_items(&[&open_settings_item, &open_cfg_item, &reload_cfg_item, &reset_cfg_item]);

    let update_item = MenuItem::new("Check for Updates", true, None);
    let about_menu = Submenu::new("About · Kuber Bassi", true);
    let app_site_item = MenuItem::new("feather.kuberbassi.com", true, None);
    let github_item = MenuItem::new("GitHub Repository", true, None);
    let website_item = MenuItem::new("kuberbassi.com", true, None);
    let email_item = MenuItem::new("me@kuberbassi.com", true, None);
    let _ = about_menu.append_items(&[&app_site_item, &github_item, &website_item, &email_item]);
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
        &about_menu,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(format!("FeatherRPC v{CURRENT_VERSION} - Lightweight Discord Rich Presence"))
        .with_icon(load_tray_icon())
        .build()
        .expect("Failed to create tray icon");

    // Start local Browser Companion + Settings HTTP server (127.0.0.1:<companion_port>)
    let shared_companion: SharedCompanion = Arc::new(Mutex::new(None));
    let wake_signal: WakeSignal = Arc::new((Mutex::new(false), Condvar::new()));
    let companion_port = start_server(
        Arc::clone(&shared_companion),
        Arc::clone(&wake_signal),
        Arc::clone(&cfg),
        Arc::clone(&cfg_version),
    );

    // Background media + Discord RPC loop
    let running = Arc::new(AtomicBool::new(true));
    let bg_running = Arc::clone(&running);
    let bg_cfg = Arc::clone(&cfg);
    let bg_cfg_ver = Arc::clone(&cfg_version);
    let bg_companion = Arc::clone(&shared_companion);
    let bg_wake = Arc::clone(&wake_signal);
    let bg_handle = std::thread::spawn(move || {
        let mut snapshot = bg_cfg.lock().unwrap().clone();
        let mut seen_cfg_ver = bg_cfg_ver.load(Ordering::Acquire);
        let mut ipc = DiscordIpc::new(snapshot.general.discord_app_id.clone());
        let mut media_manager = None;
        let mut last_state = MediaState::Idle;
        let mut track_start_ts: Option<u64> = None;
        let mut activity_active = false;
        let mut last_sent: Option<SentActivity> = None;

        while bg_running.load(Ordering::Relaxed) {
            let cur_ver = bg_cfg_ver.load(Ordering::Acquire);
            if cur_ver != seen_cfg_ver {
                snapshot = bg_cfg.lock().unwrap().clone();
                seen_cfg_ver = cur_ver;
                ipc.set_app_id(snapshot.general.discord_app_id.clone());
                last_sent = None;
            }

            // Prefer fresh Browser Companion data (within 10s) if available
            let companion_state = {
                let guard = bg_companion.lock().unwrap();
                guard.as_ref().and_then(|st| {
                    if st.updated_at.elapsed() < Duration::from_secs(10) {
                        Some(st.data.clone())
                    } else {
                        None
                    }
                })
            };

            if let Some(comp) = companion_state {
                if !comp.is_playing {
                    if activity_active {
                        ipc.clear_activity();
                        activity_active = false;
                        last_sent = None;
                        trim_working_set();
                    }
                    last_state = MediaState::Idle;
                    track_start_ts = None;
                    wait_for_next_tick(&bg_wake, IDLE_POLL_INTERVAL);
                    continue;
                }

                let platform_enabled = match comp.platform.as_str() {
                    "YouTube Music" => snapshot.platforms.youtube_music,
                    "Apple Music" => snapshot.platforms.apple_music,
                    "Netflix" => snapshot.platforms.netflix,
                    "Prime Video" => snapshot.platforms.prime_video,
                    "JioHotstar" => snapshot.platforms.jiohotstar,
                    "Twitch" => snapshot.platforms.twitch,
                    "Disney+" => snapshot.platforms.disney_plus,
                    "Crunchyroll" => snapshot.platforms.crunchyroll,
                    "Plex" => snapshot.platforms.plex,
                    "SoundCloud" => snapshot.platforms.soundcloud,
                    "Tidal" => snapshot.platforms.tidal,
                    "VLC" => snapshot.platforms.vlc,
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
                        "Apple Music" => &snapshot.app_ids.apple_music,
                        "Netflix" => &snapshot.app_ids.netflix,
                        "Prime Video" => &snapshot.app_ids.prime_video,
                        "JioHotstar" => &snapshot.app_ids.jiohotstar,
                        "Twitch" => &snapshot.app_ids.twitch,
                        "Disney+" => &snapshot.app_ids.disney_plus,
                        "Crunchyroll" => &snapshot.app_ids.crunchyroll,
                        "Plex" => &snapshot.app_ids.plex,
                        "SoundCloud" => &snapshot.app_ids.soundcloud,
                        "Tidal" => &snapshot.app_ids.tidal,
                        "VLC" => &snapshot.app_ids.vlc,
                        _ => "",
                    };
                    let target_app_id = if custom_id.is_empty() {
                        snapshot.general.discord_app_id.clone()
                    } else {
                        custom_id.to_string()
                    };
                    ipc.set_app_id(target_app_id.clone());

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
                            (Some(start), Some(start.saturating_add(dur)))
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    };
                    let icon_url = artwork::platform_icon_url(&comp.platform);
                    let fallback_art = if comp.artwork_url.is_none() && activity_type == 2 {
                        let artist_hint = comp.subtitle.split('•').next().unwrap_or(&comp.subtitle).trim();
                        artwork::fetch_album_art_for_platform(&comp.platform, &comp.title, artist_hint)
                    } else {
                        None
                    };
                    let large_img = comp
                        .artwork_url
                        .as_deref()
                        .or(fallback_art.as_deref())
                        .unwrap_or(artwork::FALLBACK_COVER_URL);

                    let candidate = SentActivity {
                        app_id: target_app_id,
                        details: comp.title.clone(),
                        state: comp.subtitle.clone(),
                        activity_type,
                        large_image: large_img.to_string(),
                        large_text: comp.platform.clone(),
                        small_image: icon_url.to_string(),
                        small_text: comp.platform.clone(),
                        start_ts,
                        end_ts,
                    };

                    let needs_send = !ipc.is_connected()
                        || last_sent.as_ref().is_none_or(|prev| !prev.matches_approx(&candidate));

                    if needs_send
                        && ipc.set_activity(Activity {
                            details: &candidate.details,
                            state: &candidate.state,
                            activity_type: candidate.activity_type,
                            large_image: Some(&candidate.large_image),
                            large_text: Some(&candidate.large_text),
                            small_image: Some(&candidate.small_image),
                            small_text: Some(&candidate.small_text),
                            start_ts: candidate.start_ts,
                            end_ts: candidate.end_ts,
                        })
                    {
                        last_sent = Some(candidate);
                        activity_active = true;
                    }
                    last_state = MediaState::Idle;
                    wait_for_next_tick(&bg_wake, PLAYING_POLL_INTERVAL);
                    continue;
                } else {
                    if activity_active {
                        ipc.clear_activity();
                        activity_active = false;
                        last_sent = None;
                        trim_working_set();
                    }
                    last_state = MediaState::Idle;
                    track_start_ts = None;
                    wait_for_next_tick(&bg_wake, IDLE_POLL_INTERVAL);
                    continue;
                }
            }

            let current = poll_media(&snapshot, &mut media_manager);
            let next_wait = match &current {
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
                        "apple_music" => &snapshot.app_ids.apple_music,
                        "netflix" => &snapshot.app_ids.netflix,
                        "prime_video" => &snapshot.app_ids.prime_video,
                        "jiohotstar" => &snapshot.app_ids.jiohotstar,
                        "twitch" => &snapshot.app_ids.twitch,
                        "disney_plus" => &snapshot.app_ids.disney_plus,
                        "crunchyroll" => &snapshot.app_ids.crunchyroll,
                        "plex" => &snapshot.app_ids.plex,
                        "soundcloud" => &snapshot.app_ids.soundcloud,
                        "tidal" => &snapshot.app_ids.tidal,
                        "vlc" => &snapshot.app_ids.vlc,
                        _ => "",
                    };
                    let target_app_id = if custom_id.is_empty() {
                        snapshot.general.discord_app_id.clone()
                    } else {
                        custom_id.to_string()
                    };
                    ipc.set_app_id(target_app_id.clone());

                    let now_secs = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs());

                    let (start_ts, end_ts) = if snapshot.general.show_timestamps {
                        if let (Some(now), Some(pos), Some(dur)) =
                            (now_secs, *position_secs, *duration_secs)
                        {
                            let start = now.saturating_sub(pos);
                            (Some(start), Some(start.saturating_add(dur)))
                        } else {
                            let same_track = matches!(
                                (&current, &last_state),
                                (
                                    MediaState::Playing { platform_key: k1, title: t1, artist: a1, .. },
                                    MediaState::Playing { platform_key: k2, title: t2, artist: a2, .. },
                                ) if k1 == k2 && t1 == t2 && a1 == a2
                            );
                            if !same_track {
                                track_start_ts = now_secs;
                            }
                            (track_start_ts, None)
                        }
                    } else {
                        (None, None)
                    };

                    let art_url = if *activity_type == 2 {
                        artwork::fetch_album_art_for_platform(platform, title, artist)
                    } else {
                        None
                    };
                    let icon_url = artwork::platform_icon_url(platform);
                    let large_img = art_url.as_deref().unwrap_or(artwork::FALLBACK_COVER_URL);

                    let candidate = SentActivity {
                        app_id: target_app_id,
                        details: details.clone(),
                        state: state.clone(),
                        activity_type: *activity_type,
                        large_image: large_img.to_string(),
                        large_text: (*platform).to_string(),
                        small_image: icon_url.to_string(),
                        small_text: (*platform).to_string(),
                        start_ts,
                        end_ts,
                    };

                    let needs_send = !ipc.is_connected()
                        || last_sent.as_ref().is_none_or(|prev| !prev.matches_approx(&candidate));

                    if needs_send
                        && ipc.set_activity(Activity {
                            details: &candidate.details,
                            state: &candidate.state,
                            activity_type: candidate.activity_type,
                            large_image: Some(&candidate.large_image),
                            large_text: Some(&candidate.large_text),
                            small_image: Some(&candidate.small_image),
                            small_text: Some(&candidate.small_text),
                            start_ts: candidate.start_ts,
                            end_ts: candidate.end_ts,
                        })
                    {
                        last_sent = Some(candidate);
                        activity_active = true;
                    }
                    PLAYING_POLL_INTERVAL
                }
                MediaState::Hidden(_) | MediaState::Idle => {
                    if activity_active {
                        ipc.clear_activity();
                        activity_active = false;
                        last_sent = None;
                        track_start_ts = None;
                        trim_working_set();
                    }
                    IDLE_POLL_INTERVAL
                }
            };
            last_state = current;
            wait_for_next_tick(&bg_wake, next_wait);
        }
        ipc.clear_activity();
    });

    let ui_event = unsafe { CreateEventW(None, false, false, None).expect("Failed to create UI wake event") };
    let _ui_event_guard = OwnedHandle(ui_event);
    let ui_wake = UiWake(ui_event.0 as usize);
    let update_in_flight = Arc::new(AtomicBool::new(false));
    let mut available_update: Option<UpdateInfo> = None;

    // Periodic background update checker (checks ~10s after start + every 6h, retries on offline boot)
    let (update_tx, update_rx) = mpsc::channel::<UpdateMsg>();
    let update_wake: WakeSignal = Arc::new((Mutex::new(false), Condvar::new()));
    let upd_running = Arc::clone(&running);
    let upd_cfg = Arc::clone(&cfg);
    let upd_wake = Arc::clone(&update_wake);
    let upd_tx = update_tx.clone();
    let upd_handle = std::thread::spawn(move || {
        // Brief startup delay so networking/Wi-Fi is ready on boot
        wait_for_next_tick(&upd_wake, Duration::from_secs(10));
        let mut retries_left: u8 = 3;

        while upd_running.load(Ordering::Relaxed) {
            let (check_enabled, auto_install, repo) = {
                let c = upd_cfg.lock().unwrap();
                (
                    c.updater.check_on_startup,
                    c.updater.auto_install,
                    c.updater.repo.clone(),
                )
            };

            let next_wait = if check_enabled {
                match check_for_updates(&repo) {
                    UpdateStatus::Available(info) => {
                        retries_left = 0;
                        let _ = upd_tx.send(UpdateMsg::Checked {
                            status: UpdateStatus::Available(info),
                            install_if_available: auto_install,
                        });
                        ui_wake.signal();
                        trim_working_set();
                        UPDATE_CHECK_INTERVAL
                    }
                    UpdateStatus::UpToDate => {
                        retries_left = 0;
                        trim_working_set();
                        UPDATE_CHECK_INTERVAL
                    }
                    UpdateStatus::Error => {
                        trim_working_set();
                        if retries_left > 0 {
                            retries_left -= 1;
                            UPDATE_RETRY_INTERVAL
                        } else {
                            UPDATE_CHECK_INTERVAL
                        }
                    }
                }
            } else {
                UPDATE_CHECK_INTERVAL
            };

            wait_for_next_tick(&upd_wake, next_wait);
        }
    });

    // Forward tray menu events to wake MsgWaitForMultipleObjectsEx immediately (0% idle CPU)
    let (menu_tx, menu_rx) = mpsc::channel::<MenuEvent>();
    MenuEvent::set_event_handler(Some(move |event| {
        let _ = menu_tx.send(event);
        ui_wake.signal();
    }));

    // Trim initial startup working set (PNG decoder, uxtheme, tray init)
    trim_working_set();

    // Main event-driven Win32 + tray menu loop (0 wakeups/sec when idle, modal-loop safe)
    unsafe {
        let mut msg = MSG::default();
        let handles = [ui_event];
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    running.store(false, Ordering::Relaxed);
                    notify_wake(&wake_signal);
                    notify_wake(&update_wake);
                    let _ = bg_handle.join();
                    let _ = upd_handle.join();
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            while let Ok(umsg) = update_rx.try_recv() {
                match umsg {
                    UpdateMsg::Checked {
                        status,
                        install_if_available,
                    } => {
                        update_in_flight.store(false, Ordering::Relaxed);
                        match status {
                            UpdateStatus::Available(info) => {
                                let ver = info.version.clone();
                                available_update = Some(info.clone());
                                let _ = tray_icon.set_tooltip(Some(format!(
                                    "FeatherRPC v{CURRENT_VERSION} — Update v{ver} available"
                                )));
                                if install_if_available
                                    && update_in_flight
                                        .compare_exchange(
                                            false,
                                            true,
                                            Ordering::SeqCst,
                                            Ordering::Relaxed,
                                        )
                                        .is_ok()
                                {
                                    update_item.set_text(format!("Installing v{ver}..."));
                                    let repo = cfg.lock().unwrap().updater.repo.clone();
                                    spawn_install(
                                        repo,
                                        info,
                                        update_tx.clone(),
                                        Arc::clone(&update_in_flight),
                                        ui_wake,
                                    );
                                } else {
                                    update_item.set_text(format!(
                                        "Install Update (v{ver})"
                                    ));
                                }
                            }
                            UpdateStatus::UpToDate => {
                                available_update = None;
                                update_item.set_text("Up to Date");
                            }
                            UpdateStatus::Error => {
                                update_item.set_text("Update Check Failed");
                            }
                        }
                    }
                    UpdateMsg::InstallSucceeded => {
                        // New binary has already been spawned; shut down cleanly to hand over.
                        running.store(false, Ordering::Relaxed);
                        notify_wake(&wake_signal);
                        notify_wake(&update_wake);
                        let _ = bg_handle.join();
                        let _ = upd_handle.join();
                        return;
                    }
                    UpdateMsg::InstallFailed(info) => {
                        update_item.set_text(format!("Install Update (v{})", info.version));
                        let _ = open::that(&info.url);
                    }
                }
            }

            while let Ok(event) = menu_rx.try_recv() {
                let id = event.id;
                if id == quit_item.id() {
                    running.store(false, Ordering::Relaxed);
                    notify_wake(&wake_signal);
                    notify_wake(&update_wake);
                    let _ = bg_handle.join();
                    let _ = upd_handle.join();
                    return;
                } else if id == app_site_item.id() {
                    let _ = open::that("https://feather.kuberbassi.com/");
                } else if id == github_item.id() {
                    let _ = open::that(REPO_URL);
                } else if id == website_item.id() {
                    let _ = open::that("https://kuberbassi.com");
                } else if id == email_item.id() {
                    let _ = open::that("mailto:me@kuberbassi.com");
                } else if id == open_settings_item.id() {
                    let _ = open::that(format!("http://127.0.0.1:{companion_port}/settings"));
                } else if id == open_cfg_item.id() {
                    let _ = open::that(config::config_path());
                } else if id == reload_cfg_item.id() {
                    let (new_cfg, _) = load_or_init();
                    privacy_item.set_checked(new_cfg.general.privacy_mode);
                    timestamps_item.set_checked(new_cfg.general.show_timestamps);
                    ytm_item.set_checked(new_cfg.platforms.youtube_music);
                    am_item.set_checked(new_cfg.platforms.apple_music);
                    nf_item.set_checked(new_cfg.platforms.netflix);
                    pv_item.set_checked(new_cfg.platforms.prime_video);
                    jh_item.set_checked(new_cfg.platforms.jiohotstar);
                    om_item.set_checked(new_cfg.platforms.other_media);
                    *cfg.lock().unwrap() = new_cfg;
                    cfg_version.fetch_add(1, Ordering::Release);
                    notify_wake(&wake_signal);
                    notify_wake(&update_wake);
                } else if id == reset_cfg_item.id() {
                    if let Ok(new_cfg) = reset_to_defaults() {
                        privacy_item.set_checked(new_cfg.general.privacy_mode);
                        timestamps_item.set_checked(new_cfg.general.show_timestamps);
                        ytm_item.set_checked(new_cfg.platforms.youtube_music);
                        am_item.set_checked(new_cfg.platforms.apple_music);
                        nf_item.set_checked(new_cfg.platforms.netflix);
                        pv_item.set_checked(new_cfg.platforms.prime_video);
                        jh_item.set_checked(new_cfg.platforms.jiohotstar);
                        om_item.set_checked(new_cfg.platforms.other_media);
                        *cfg.lock().unwrap() = new_cfg;
                        cfg_version.fetch_add(1, Ordering::Release);
                        notify_wake(&wake_signal);
                        notify_wake(&update_wake);
                    }
                } else if id == update_item.id() {
                    if update_in_flight
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
                        .is_ok()
                    {
                        let repo = cfg.lock().unwrap().updater.repo.clone();
                        if let Some(info) = available_update.clone() {
                            update_item.set_text(format!("Installing v{}...", info.version));
                            spawn_install(
                                repo,
                                info,
                                update_tx.clone(),
                                Arc::clone(&update_in_flight),
                                ui_wake,
                            );
                        } else {
                            let tx = update_tx.clone();
                            let inflight = Arc::clone(&update_in_flight);
                            update_item.set_text("Checking for Updates...");
                            std::thread::spawn(move || {
                                let status = check_for_updates(&repo);
                                inflight.store(false, Ordering::Relaxed);
                                let _ = tx.send(UpdateMsg::Checked {
                                    status,
                                    install_if_available: true,
                                });
                                ui_wake.signal();
                                trim_working_set();
                            });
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
                    } else if id == am_item.id() {
                        c.platforms.apple_music = am_item.is_checked();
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
                    cfg_version.fetch_add(1, Ordering::Release);
                    notify_wake(&wake_signal);
                }
            }

            let wait_res = MsgWaitForMultipleObjectsEx(
                Some(&handles),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if wait_res == WAIT_OBJECT_0 {
                // Event signaled; loop drains update_rx / menu_rx cleanly
                continue;
            }
        }
    }
}
