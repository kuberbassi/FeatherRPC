use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_DISCORD_APP_ID: &str = "1300000000000000000";

pub const DEFAULT_CONFIG_TOML: &str = r#"# FeatherRPC Configuration
# Edit this file or use the system tray right-click menu.
# If this file ever breaks, use Tray -> Config -> Reset to Defaults.

[general]
# Replace with your own Discord Application ID if you want custom assets
discord_app_id = "1300000000000000000"
privacy_mode = false
show_timestamps = true
# Apps that Discord already handles natively (FeatherRPC will not overwrite them)
defer_apps = ["spotify", "crunchyroll"]

[privacy]
# Hide presence if any of these words appear in the title or artist (case-insensitive)
hide_keywords = ["incognito", "inprivate", "private", "password"]

[platforms]
youtube_music = true
netflix = true
prime_video = true
jiohotstar = true
other_media = true

# Optional: set per-platform Discord Application IDs so Discord shows
# "Listening to YouTube Music", "Watching Netflix", etc.
[app_ids]
youtube_music = ""
netflix = ""
prime_video = ""
jiohotstar = ""

[updater]
repo = "kuberbassi/FeatherRPC"
check_on_startup = true
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub privacy: PrivacyConfig,
    pub platforms: PlatformsConfig,
    pub app_ids: AppIdsConfig,
    pub updater: UpdaterConfig,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppIdsConfig {
    pub youtube_music: String,
    pub netflix: String,
    pub prime_video: String,
    pub jiohotstar: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub discord_app_id: String,
    pub privacy_mode: bool,
    pub show_timestamps: bool,
    pub defer_apps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivacyConfig {
    pub hide_keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlatformsConfig {
    pub youtube_music: bool,
    pub netflix: bool,
    pub prime_video: bool,
    pub jiohotstar: bool,
    pub other_media: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdaterConfig {
    pub repo: String,
    pub check_on_startup: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            privacy: PrivacyConfig::default(),
            platforms: PlatformsConfig::default(),
            app_ids: AppIdsConfig::default(),
            updater: UpdaterConfig::default(),
        }
    }
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            discord_app_id: DEFAULT_DISCORD_APP_ID.to_string(),
            privacy_mode: false,
            show_timestamps: true,
            defer_apps: vec!["spotify".to_string(), "crunchyroll".to_string()],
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
            netflix: true,
            prime_video: true,
            jiohotstar: true,
            other_media: true,
        }
    }
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            repo: "kuberbassi/FeatherRPC".to_string(),
            check_on_startup: true,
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
