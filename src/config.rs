use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_DISCORD_APP_ID: &str = "1577588474964615228";

pub const DEFAULT_CONFIG_TOML: &str = r#"# FeatherRPC Configuration
# Edit this file or use the system tray right-click menu.
# If this file ever breaks, use Tray -> Config -> Reset to Defaults.

[general]
privacy_mode = false
show_timestamps = true
# Apps that Discord already handles natively (FeatherRPC will not overwrite them)
defer_apps = ["spotify", "crunchyroll"]

[privacy]
# Hide presence if any of these words appear in the title or artist (case-insensitive)
hide_keywords = ["incognito", "inprivate", "private", "password"]

[platforms]
youtube_music = true
apple_music = true
netflix = true
prime_video = true
jiohotstar = true
other_media = true

# Optional: set per-platform Discord Application IDs so Discord shows
# "Listening to YouTube Music", "Listening to Apple Music", "Watching Netflix", etc.
[app_ids]
youtube_music = ""
apple_music = ""
netflix = ""
prime_video = ""
jiohotstar = ""

[updater]
repo = "kuberbassi/FeatherRPC"
check_on_startup = true
auto_install = true
"#;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub privacy: PrivacyConfig,
    pub platforms: PlatformsConfig,
    pub app_ids: AppIdsConfig,
    pub updater: UpdaterConfig,
}

pub const DEFAULT_COMPANION_PORT: u16 = 46273;

fn default_true() -> bool {
    true
}

fn default_companion_port() -> u16 {
    DEFAULT_COMPANION_PORT
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppIdsConfig {
    pub youtube_music: String,
    pub apple_music: String,
    pub netflix: String,
    pub prime_video: String,
    pub jiohotstar: String,
    pub twitch: String,
    pub disney_plus: String,
    pub crunchyroll: String,
    pub plex: String,
    pub soundcloud: String,
    pub tidal: String,
    pub vlc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub discord_app_id: String,
    pub privacy_mode: bool,
    pub show_timestamps: bool,
    pub defer_apps: Vec<String>,
    #[serde(default = "default_companion_port")]
    pub companion_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivacyConfig {
    pub hide_keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlatformsConfig {
    #[serde(default = "default_true")]
    pub youtube_music: bool,
    #[serde(default = "default_true")]
    pub apple_music: bool,
    #[serde(default = "default_true")]
    pub netflix: bool,
    #[serde(default = "default_true")]
    pub prime_video: bool,
    #[serde(default = "default_true")]
    pub jiohotstar: bool,
    #[serde(default = "default_true")]
    pub twitch: bool,
    #[serde(default = "default_true")]
    pub disney_plus: bool,
    #[serde(default = "default_true")]
    pub crunchyroll: bool,
    #[serde(default = "default_true")]
    pub plex: bool,
    #[serde(default = "default_true")]
    pub soundcloud: bool,
    #[serde(default = "default_true")]
    pub tidal: bool,
    #[serde(default = "default_true")]
    pub vlc: bool,
    #[serde(default = "default_true")]
    pub other_media: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdaterConfig {
    pub repo: String,
    pub check_on_startup: bool,
    pub auto_install: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            discord_app_id: DEFAULT_DISCORD_APP_ID.to_string(),
            privacy_mode: false,
            show_timestamps: true,
            defer_apps: vec!["spotify".to_string(), "crunchyroll".to_string()],
            companion_port: DEFAULT_COMPANION_PORT,
        }
    }
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            hide_keywords: vec![
                "incognito".to_string(),
                "inprivate".to_string(),
                "private".to_string(),
                "password".to_string(),
            ],
        }
    }
}

impl Default for PlatformsConfig {
    fn default() -> Self {
        Self {
            youtube_music: true,
            apple_music: true,
            netflix: true,
            prime_video: true,
            jiohotstar: true,
            twitch: true,
            disney_plus: true,
            crunchyroll: true,
            plex: true,
            soundcloud: true,
            tidal: true,
            vlc: true,
            other_media: true,
        }
    }
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            repo: "kuberbassi/FeatherRPC".to_string(),
            check_on_startup: true,
            auto_install: true,
        }
    }
}

pub fn config_dir() -> PathBuf {
    ProjectDirs::from("com", "kuberbassi", "FeatherRPC")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// Loads `config.toml`, creating it if missing.
/// Returns `(Config, Option<String>)` where the second element is a warning if parsing failed.
pub fn load_or_init() -> (Config, Option<String>) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if !path.exists() {
        let _ = fs::write(&path, DEFAULT_CONFIG_TOML);
        return (Config::default(), None);
    }

    match fs::read_to_string(&path) {
        Ok(contents) => match toml::from_str::<Config>(&contents) {
            Ok(cfg) => {
                let bak = path.with_extension("toml.bak");
                let _ = fs::write(&bak, &contents);
                (cfg, None)
            }
            Err(e) => (
                Config::default(),
                Some(format!("Invalid config.toml (using defaults): {e}")),
            ),
        },
        Err(e) => (
            Config::default(),
            Some(format!("Could not read config.toml: {e}")),
        ),
    }
}

pub fn save(cfg: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let serialized = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&path, serialized).map_err(|e| e.to_string())
}

pub fn reset_to_defaults() -> Result<Config, String> {
    let path = config_path();
    if path.exists() {
        let broken = path.with_extension("toml.broken");
        let _ = fs::copy(&path, &broken);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, DEFAULT_CONFIG_TOML).map_err(|e| e.to_string())?;
    Ok(Config::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_apple_music_defaults_enabled() {
        let old_toml = r#"
[platforms]
youtube_music = true
netflix = false

[app_ids]
youtube_music = "12345"
"#;
        let parsed: Config = toml::from_str(old_toml).expect("valid legacy config");
        assert!(parsed.platforms.youtube_music);
        assert!(parsed.platforms.apple_music);
        assert!(parsed.platforms.twitch);
        assert!(parsed.platforms.plex);
        assert_eq!(parsed.general.companion_port, DEFAULT_COMPANION_PORT);
        assert!(!parsed.platforms.netflix);
        assert_eq!(parsed.app_ids.youtube_music, "12345");
        assert_eq!(parsed.app_ids.apple_music, "");
    }
}
