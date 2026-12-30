//! Shared configuration loaded from `config.toml`.
//!
//! The same file is read by `sync`, `player` and the importers so the user only
//! edits one place. All sections are optional and fall back to defaults, which
//! keeps old configs working.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::user_data::ThemeMode;

/// Default number of latest channel messages inspected per sync pass.
pub const DEFAULT_SCAN_LIMIT: usize = 1000;
/// Default log rotation threshold (5 MiB).
pub const DEFAULT_MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// Default OpenAI-compatible endpoint of tooken.club.
pub const DEFAULT_AI_BASE_URL: &str = "https://tooken.club/v1";
/// Default chat model on tooken.club.
pub const DEFAULT_AI_MODEL: &str = "deepseek-v4.1-flash-1214";

/// Audio quality requested from yt-dlp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioQuality {
    #[default]
    #[serde(rename = "best")]
    Best,
    #[serde(rename = "128")]
    Kbps128,
    #[serde(rename = "192")]
    Kbps192,
    #[serde(rename = "320")]
    Kbps320,
}

impl AudioQuality {
    pub fn kbps(self) -> Option<u32> {
        match self {
            AudioQuality::Best => None,
            AudioQuality::Kbps128 => Some(128),
            AudioQuality::Kbps192 => Some(192),
            AudioQuality::Kbps320 => Some(320),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AudioQuality::Best => "best",
            AudioQuality::Kbps128 => "128",
            AudioQuality::Kbps192 => "192",
            AudioQuality::Kbps320 => "320",
        }
    }

    pub const ALL: [AudioQuality; 4] = [
        AudioQuality::Best,
        AudioQuality::Kbps128,
        AudioQuality::Kbps192,
        AudioQuality::Kbps320,
    ];
}

/// What to do when a track reaches its natural end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackEndBehavior {
    /// Advance to the next track in the queue.
    #[default]
    Next,
    /// Stop after the current track.
    Stop,
}

/// One saved API-key profile for the AI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiKey {
    pub name: String,
    pub api_key: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// Last known problem, e.g. "баланс закончился" or "неверный ключ".
    #[serde(default)]
    pub status: Option<String>,
}

/// `[ai]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
    /// Number of tracks sent per categorisation request (clamped to 20..=50).
    pub batch_size: usize,
    pub timeout_secs: u64,
    pub max_retries: u32,
    /// Minimum pause between two network calls, in milliseconds.
    pub rate_limit_ms: u64,
    /// Additional saved keys selectable in the settings screen.
    pub keys: Vec<AiKey>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_AI_BASE_URL.to_string(),
            api_key: String::new(),
            model: DEFAULT_AI_MODEL.to_string(),
            temperature: 0.2,
            batch_size: 30,
            timeout_secs: 60,
            max_retries: 3,
            rate_limit_ms: 1000,
            keys: Vec::new(),
        }
    }
}

impl AiConfig {
    pub fn effective_base_url(&self) -> &str {
        let trimmed = self.base_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            DEFAULT_AI_BASE_URL
        } else {
            trimmed
        }
    }

    pub fn effective_model(&self) -> &str {
        let trimmed = self.model.trim();
        if trimmed.is_empty() {
            DEFAULT_AI_MODEL
        } else {
            trimmed
        }
    }

    pub fn has_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }

    pub fn clamped_batch_size(&self) -> usize {
        self.batch_size.clamp(20, 50)
    }

    pub fn clamped_temperature(&self) -> f32 {
        if self.temperature.is_finite() {
            self.temperature.clamp(0.0, 2.0)
        } else {
            0.2
        }
    }
}

/// `[import]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportConfig {
    /// Path to the yt-dlp executable; empty means "find in PATH".
    pub yt_dlp: Option<String>,
    pub quality: AudioQuality,
    /// Spotify Web API credentials (client credentials flow).
    pub spotify_client_id: Option<String>,
    pub spotify_client_secret: Option<String>,
    /// Optional path to ffmpeg; empty means "find in PATH".
    pub ffmpeg: Option<String>,
}

impl Default for ImportConfig {
    fn default() -> Self {
        Self {
            yt_dlp: None,
            quality: AudioQuality::Best,
            spotify_client_id: None,
            spotify_client_secret: None,
            ffmpeg: None,
        }
    }
}

impl ImportConfig {
    pub fn yt_dlp_path(&self) -> String {
        self.yt_dlp
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .unwrap_or("yt-dlp")
            .to_string()
    }

    pub fn ffmpeg_path(&self) -> String {
        self.ffmpeg
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .unwrap_or("ffmpeg")
            .to_string()
    }

    pub fn spotify_credentials(&self) -> Option<(String, String)> {
        let id = self.spotify_client_id.as_deref()?.trim();
        let secret = self.spotify_client_secret.as_deref()?.trim();
        if id.is_empty() || secret.is_empty() {
            None
        } else {
            Some((id.to_string(), secret.to_string()))
        }
    }
}

/// `[ui]` section. `None` fields fall back to the profile (`user_data.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub theme: Option<ThemeMode>,
    pub accent: Option<String>,
    /// Interface scale, 0.8..=1.4 (1.0 = normal).
    pub font_size: Option<f32>,
    pub show_covers: Option<bool>,
    pub track_end: Option<TrackEndBehavior>,
    pub crossfade: Option<bool>,
    pub normalize_volume: Option<bool>,
}

/// Contents of `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    // --- Telegram sync -----------------------------------------------------
    pub api_id: i32,
    pub api_hash: String,
    pub channel: String,
    pub library_dir: PathBuf,
    pub interval_sec: u64,
    pub session_path: Option<PathBuf>,
    pub proxy: Option<String>,
    pub scan_limit: Option<usize>,
    pub max_log_bytes: Option<u64>,

    // --- Extended sections -------------------------------------------------
    pub ai: AiConfig,
    pub import: ImportConfig,
    pub ui: UiConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_id: 0,
            api_hash: String::new(),
            channel: String::new(),
            library_dir: PathBuf::from("library"),
            interval_sec: 900,
            session_path: None,
            proxy: None,
            scan_limit: None,
            max_log_bytes: None,
            ai: AiConfig::default(),
            import: ImportConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

/// Fully resolved filesystem locations for one sync process.
#[derive(Debug, Clone)]
pub struct Paths {
    pub library_dir: PathBuf,
    pub session_path: PathBuf,
    pub log_file: PathBuf,
    pub scan_limit: usize,
    pub max_log_bytes: u64,
}

impl Config {
    /// Parse a config from TOML text without validating the Telegram part.
    pub fn parse(raw: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(raw)
    }

    /// Load a config file. Missing files are an error for `sync`; the player
    /// uses [`Config::load_or_default`] instead.
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|err| format!("не удалось прочитать конфиг {}: {err}", path.display()))?;
        let config: Config = toml::from_str(&raw)
            .map_err(|err| format!("некорректный TOML в {}: {err}", path.display()))?;
        Ok(config)
    }

    /// Load a config, returning defaults when the file does not exist.
    pub fn load_or_default(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::load(path)
    }

    /// Serialize the config back to `config.toml` atomically.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let raw = toml::to_string_pretty(self)
            .map_err(|err| format!("не удалось сериализовать конфиг: {err}"))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("не удалось создать {}: {err}", parent.display()))?;
            }
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, raw)
            .map_err(|err| format!("не удалось записать {}: {err}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .map_err(|err| format!("не удалось сохранить {}: {err}", path.display()))?;
        Ok(())
    }

    /// Validate the Telegram part of the config (used by `sync`).
    pub fn validate(&self) -> Result<(), String> {
        if self.api_id <= 0 {
            return Err(
                "api_id должен быть положительным числом (получите на https://my.telegram.org)"
                    .into(),
            );
        }
        let hash = self.api_hash.trim();
        if hash.len() != 32 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(
                "api_hash должен состоять из 32 hex-символов (получите на https://my.telegram.org)"
                    .into(),
            );
        }
        if self.channel.trim().is_empty() {
            return Err("channel не может быть пустым".into());
        }
        if self.interval_sec == 0 {
            return Err("interval_sec должен быть больше нуля".into());
        }
        if self.library_dir.as_os_str().is_empty() {
            return Err("library_dir не может быть пустым".into());
        }
        if let Some(proxy) = &self.proxy {
            let proxy = proxy.trim();
            if !proxy.is_empty() && !proxy.starts_with("socks5://") {
                return Err("proxy: поддерживается только схема socks5://host:port".into());
            }
        }
        if self.scan_limit == Some(0) {
            return Err("scan_limit должен быть больше нуля".into());
        }
        Ok(())
    }

    /// Resolve relative paths against the directory containing the config.
    pub fn resolve_paths(&self, config_dir: &Path) -> Paths {
        let data_dir = default_data_dir();
        let library_dir = absolutize(config_dir, &self.library_dir);
        let session_path = self
            .session_path
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| absolutize(config_dir, p))
            .unwrap_or_else(|| data_dir.join("session"));
        Paths {
            library_dir,
            session_path,
            log_file: data_dir.join("sync.log"),
            scan_limit: self.scan_limit.unwrap_or(DEFAULT_SCAN_LIMIT),
            max_log_bytes: self.max_log_bytes.unwrap_or(DEFAULT_MAX_LOG_BYTES),
        }
    }

    /// Resolve a path relative to the config directory (or current dir).
    pub fn resolve_relative(&self, config_dir: &Path, path: &Path) -> PathBuf {
        absolutize(config_dir, path)
    }

    pub fn proxy_url(&self) -> Option<String> {
        self.proxy
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
    }
}

/// Platform-specific data directory (`~/.local/share/minispot` on Linux,
/// `%APPDATA%\\minispot\\data` on Windows, etc.).
pub fn default_data_dir() -> PathBuf {
    ProjectDirs::from("", "", "minispot")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".minispot"))
}

fn absolutize(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        Config {
            api_id: 12345,
            api_hash: "0123456789abcdef0123456789abcdef".into(),
            channel: "@music".into(),
            library_dir: PathBuf::from("library"),
            interval_sec: 900,
            ..Config::default()
        }
    }

    #[test]
    fn validates_credentials_and_limits() {
        let mut cfg = sample();
        assert!(cfg.validate().is_ok());

        cfg.api_id = 0;
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.api_hash = "short".into();
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.channel = "  ".into();
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.interval_sec = 0;
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.proxy = Some("http://127.0.0.1:8080".into());
        assert!(cfg.validate().is_err());
        cfg.proxy = Some("socks5://127.0.0.1:9050".into());
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn parses_example_config_and_defaults() {
        let raw = r#"
api_id = 12345
api_hash = "0123456789abcdef0123456789abcdef"
channel = "@music"
library_dir = "library"
interval_sec = 900

[ai]
base_url = "https://tooken.club/v1"
api_key = "placeholder"
model = "deepseek-v4.1-flash-1214"
temperature = 0.1
batch_size = 25

[import]
quality = "192"
yt_dlp = "/usr/bin/yt-dlp"

[ui]
theme = "system"
font_size = 1.1
show_covers = false
track_end = "stop"
"#;
        let cfg = Config::parse(raw).expect("parse");
        assert_eq!(cfg.ai.model, "deepseek-v4.1-flash-1214");
        assert_eq!(cfg.ai.batch_size, 25);
        assert_eq!(cfg.import.quality, AudioQuality::Kbps192);
        assert_eq!(cfg.import.yt_dlp_path(), "/usr/bin/yt-dlp");
        assert_eq!(cfg.ui.theme, Some(ThemeMode::System));
        assert_eq!(cfg.ui.show_covers, Some(false));
        assert_eq!(cfg.ui.track_end, Some(TrackEndBehavior::Stop));
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn defaults_are_applied_for_old_configs() {
        let cfg = Config::parse(
            r#"
api_id = 1
api_hash = "0123456789abcdef0123456789abcdef"
channel = "@x"
library_dir = "library"
interval_sec = 10
"#,
        )
        .expect("parse");
        assert_eq!(cfg.ai.base_url, DEFAULT_AI_BASE_URL);
        assert_eq!(cfg.import.quality, AudioQuality::Best);
        assert!(cfg.ai.batch_size == 30);
        assert_eq!(cfg.ai.clamped_batch_size(), 30);
        assert_eq!(cfg.import.yt_dlp_path(), "yt-dlp");
    }

    #[test]
    fn batch_size_is_clamped_to_20_50() {
        let mut ai = AiConfig {
            batch_size: 5,
            ..AiConfig::default()
        };
        assert_eq!(ai.clamped_batch_size(), 20);
        ai.batch_size = 500;
        assert_eq!(ai.clamped_batch_size(), 50);
    }

    #[test]
    fn config_roundtrips_through_toml() {
        let mut cfg = sample();
        cfg.ai.api_key = "secret".into();
        cfg.import.quality = AudioQuality::Kbps320;
        cfg.ui.show_covers = Some(true);
        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let back = Config::parse(&text).expect("parse");
        assert_eq!(back, cfg);
    }
}
