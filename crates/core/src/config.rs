//! Shared configuration loaded from `config.toml`.
//!
//! The same file is read by `sync`, `player` and the importers so the user only
//! edits one place. All sections are optional and fall back to defaults, which
//! keeps old configs working. Secrets may also be supplied through environment
//! variables (`MINISPOT_AI_KEY`, or the name configured in `api_key_env`).

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::user_data::ThemeMode;

/// Default number of latest channel messages inspected per sync pass.
pub const DEFAULT_SCAN_LIMIT: usize = 1000;
/// Default log rotation threshold (5 MiB).
pub const DEFAULT_MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// Default AI provider.
pub const DEFAULT_AI_PROVIDER: &str = "tooken";
/// Default environment variable holding the AI API key.
pub const DEFAULT_AI_KEY_ENV: &str = "MINISPOT_AI_KEY";
/// Default OpenAI-compatible endpoint of tooken.club.
pub const DEFAULT_AI_BASE_URL: &str = "https://tooken.club/v1";
/// Default chat model on tooken.club.
pub const DEFAULT_AI_MODEL: &str = "deepseek-v4.1-flash-1214";

/// Supported AI providers. All of them speak the OpenAI-compatible
/// `POST {base_url}/chat/completions` protocol.
pub const AI_PROVIDERS: &[(&str, &str, &str, &str)] = &[
    (
        "tooken",
        "tooken",
        "https://tooken.club/v1",
        "deepseek-v4.1-flash-1214",
    ),
    (
        "openai",
        "OpenAI",
        "https://api.openai.com/v1",
        "gpt-4o-mini",
    ),
    (
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "openai/gpt-4o-mini",
    ),
    (
        "ollama",
        "Ollama (локально, без ключа)",
        "http://localhost:11434/v1",
        "llama3.2",
    ),
    ("custom", "Custom (свой base_url)", "", ""),
];

/// Default `(base_url, model)` for a provider id.
pub fn provider_defaults(provider: &str) -> (&'static str, &'static str) {
    let id = provider.trim().to_lowercase();
    for (key, _label, base_url, model) in AI_PROVIDERS {
        if *key == id {
            return (base_url, model);
        }
    }
    (DEFAULT_AI_BASE_URL, DEFAULT_AI_MODEL)
}

/// Human-readable provider label.
pub fn provider_label(provider: &str) -> &'static str {
    let id = provider.trim().to_lowercase();
    AI_PROVIDERS
        .iter()
        .find(|(key, _, _, _)| *key == id)
        .map(|(_, label, _, _)| *label)
        .unwrap_or("Custom")
}

/// Validate that an AI endpoint is safe to send a key to: HTTPS everywhere,
/// plain HTTP only for loopback (local Ollama / proxies on localhost).
pub fn validate_ai_base_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("base_url не задан".into());
    }
    let lower = url.to_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        if matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1") {
            return Ok(());
        }
        return Err(
            "base_url должен использовать https:// (http:// разрешён только для localhost)".into(),
        );
    }
    Err("base_url должен начинаться с https://".into())
}

/// Mask a secret for logs and UI: `tc_live_***`, `sk-***`, `abcd***`.
pub fn mask_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return "не задан".to_string();
    }
    let head = &trimmed[..trimmed.len().min(12)];
    let prefix = match head.rfind(['-', '_']) {
        Some(pos) => &trimmed[..=pos],
        None => &trimmed[..trimmed.len().min(4)],
    };
    format!("{prefix}***")
}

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

fn default_true() -> bool {
    true
}

/// `[ai]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    /// `tooken` | `openai` | `openrouter` | `ollama` | `custom`.
    pub provider: String,
    /// Empty means "use the provider default".
    pub base_url: String,
    /// Inline key. Prefer `api_key_env` so the key never lands on disk.
    pub api_key: String,
    /// Name of the environment variable that holds the key (takes priority
    /// over `api_key`).
    pub api_key_env: String,
    pub model: String,
    pub temperature: f32,
    /// Number of tracks sent per categorisation request (clamped to 20..=50).
    pub batch_size: usize,
    #[serde(alias = "timeout_sec")]
    pub timeout_secs: u64,
    pub max_retries: u32,
    /// Minimum pause between two network calls, in milliseconds.
    pub rate_limit_ms: u64,
    /// Additional saved keys selectable in the settings screen.
    pub keys: Vec<AiKey>,
    /// Toggle: AI categorisation is available.
    #[serde(default = "default_true")]
    pub categorize_enabled: bool,
    /// Toggle: AI search is available.
    #[serde(default = "default_true")]
    pub search_enabled: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: DEFAULT_AI_PROVIDER.to_string(),
            base_url: String::new(),
            api_key: String::new(),
            api_key_env: DEFAULT_AI_KEY_ENV.to_string(),
            model: String::new(),
            temperature: 0.2,
            batch_size: 30,
            timeout_secs: 60,
            max_retries: 3,
            rate_limit_ms: 1000,
            keys: Vec::new(),
            categorize_enabled: true,
            search_enabled: true,
        }
    }
}

impl AiConfig {
    /// Base URL from config or the provider default.
    pub fn effective_base_url(&self) -> String {
        let trimmed = self.base_url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        let (base_url, _) = provider_defaults(&self.provider);
        if base_url.is_empty() {
            DEFAULT_AI_BASE_URL.to_string()
        } else {
            base_url.trim_end_matches('/').to_string()
        }
    }

    /// Model from config or the provider default.
    pub fn effective_model(&self) -> String {
        let trimmed = self.model.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        let (_, model) = provider_defaults(&self.provider);
        if model.is_empty() {
            DEFAULT_AI_MODEL.to_string()
        } else {
            model.to_string()
        }
    }

    /// Key from the environment variable (`api_key_env` or `MINISPOT_AI_KEY`)
    /// or from `api_key` in config.toml. Environment wins.
    pub fn resolved_api_key(&self) -> String {
        let env_name = self.api_key_env.trim();
        for name in [env_name, DEFAULT_AI_KEY_ENV] {
            if name.is_empty() {
                continue;
            }
            if let Ok(value) = std::env::var(name) {
                let value = value.trim().to_string();
                if !value.is_empty() {
                    return value;
                }
            }
        }
        self.api_key.trim().to_string()
    }

    /// Ollama works without a key.
    pub fn provider_needs_key(&self) -> bool {
        !self.provider.trim().eq_ignore_ascii_case("ollama")
    }

    pub fn has_key(&self) -> bool {
        !self.resolved_api_key().is_empty() || !self.provider_needs_key()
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

    /// Masked key for display/logs (`tc_live_***` or "не задан").
    pub fn masked_key(&self) -> String {
        mask_secret(&self.resolved_api_key())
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
    /// Maximum stream cache size in MiB (LRU). Default 2048.
    pub cache_limit_mb: u64,
}

impl Default for ImportConfig {
    fn default() -> Self {
        Self {
            yt_dlp: None,
            quality: AudioQuality::Best,
            spotify_client_id: None,
            spotify_client_secret: None,
            ffmpeg: None,
            cache_limit_mb: 2048,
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

/// `[recommendations]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecsConfig {
    pub enabled: bool,
    /// External YouTube candidates via yt-dlp (requires network).
    pub external_enabled: bool,
    /// How long cached shelves stay fresh (hours).
    pub refresh_hours: u64,
}

impl Default for RecsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            external_enabled: true,
            refresh_hours: 6,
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

/// `[telegram]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelegramConfig {
    pub api_id: i32,
    pub api_hash: String,
    /// Primary channel: `@username` or `t.me/...` link.
    pub channel: String,
    /// Additional channels/chats synced together with the primary one.
    pub channels: Vec<String>,
    pub interval_sec: u64,
    pub session_path: Option<PathBuf>,
    pub proxy: Option<String>,
    pub scan_limit: Option<usize>,
    pub max_log_bytes: Option<u64>,
}

impl Default for TelegramConfig {
    fn default() -> Self {
        Self {
            api_id: 0,
            api_hash: String::new(),
            channel: String::new(),
            channels: Vec::new(),
            interval_sec: 900,
            session_path: None,
            proxy: None,
            scan_limit: None,
            max_log_bytes: None,
        }
    }
}

impl TelegramConfig {
    /// Primary channel plus additional channels, trimmed, without duplicates
    /// and empty entries.
    pub fn all_channels(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for raw in std::iter::once(&self.channel).chain(self.channels.iter()) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && !out.iter().any(|c| c == trimmed) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    /// True when credentials are present (api_id/api_hash).
    pub fn has_credentials(&self) -> bool {
        self.api_id > 0 && !self.api_hash.trim().is_empty()
    }
}

/// Contents of `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub telegram: TelegramConfig,
    pub library_dir: PathBuf,

    // --- Extended sections -------------------------------------------------
    pub ai: AiConfig,
    pub import: ImportConfig,
    pub ui: UiConfig,
    pub recommendations: RecsConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            telegram: TelegramConfig::default(),
            library_dir: PathBuf::from("library"),
            ai: AiConfig::default(),
            import: ImportConfig::default(),
            ui: UiConfig::default(),
            recommendations: RecsConfig::default(),
        }
    }
}

/// Legacy flat keys that older configs stored at the top level.
const LEGACY_TELEGRAM_KEYS: &[&str] = &[
    "api_id",
    "api_hash",
    "channel",
    "channels",
    "interval_sec",
    "session_path",
    "proxy",
    "scan_limit",
    "max_log_bytes",
];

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
    /// Parse a config from TOML text. Legacy top-level Telegram keys
    /// (`api_id`, `api_hash`, `channel`, ...) are migrated into `[telegram]`
    /// transparently.
    pub fn parse(raw: &str) -> Result<Self, toml::de::Error> {
        let mut value: toml::Value = toml::from_str(raw)?;
        if let Some(table) = value.as_table_mut() {
            let mut migrated = Vec::new();
            for key in LEGACY_TELEGRAM_KEYS {
                if let Some(v) = table.remove(*key) {
                    migrated.push((*key, v));
                }
            }
            if !migrated.is_empty() {
                let telegram = table
                    .entry("telegram".to_string())
                    .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
                if let Some(telegram) = telegram.as_table_mut() {
                    for (key, v) in migrated {
                        telegram.entry(key.to_string()).or_insert(v);
                    }
                }
            }
        }
        Config::deserialize(value)
    }

    /// Load a config file. Missing files are an error for `sync`; the player
    /// uses [`Config::load_or_default`] instead.
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|err| format!("не удалось прочитать конфиг {}: {err}", path.display()))?;
        let config: Config = Self::parse(&raw)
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

    /// Serialize the config back to `config.toml` atomically (mode 600 on
    /// Unix because it may contain API keys).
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
        restrict_permissions(&tmp);
        std::fs::rename(&tmp, path)
            .map_err(|err| format!("не удалось сохранить {}: {err}", path.display()))?;
        Ok(())
    }

    /// Validate the Telegram part of the config (used by `sync`).
    pub fn validate(&self) -> Result<(), String> {
        let tg = &self.telegram;
        if tg.api_id <= 0 {
            return Err(
                "api_id должен быть положительным числом (получите на https://my.telegram.org)"
                    .into(),
            );
        }
        let hash = tg.api_hash.trim();
        if hash.len() != 32 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(
                "api_hash должен состоять из 32 hex-символов (получите на https://my.telegram.org)"
                    .into(),
            );
        }
        if tg.channel.trim().is_empty() {
            return Err("channel не может быть пустым".into());
        }
        if tg.interval_sec == 0 {
            return Err("interval_sec должен быть больше нуля".into());
        }
        if self.library_dir.as_os_str().is_empty() {
            return Err("library_dir не может быть пустым".into());
        }
        if let Some(proxy) = &tg.proxy {
            let proxy = proxy.trim();
            if !proxy.is_empty() && !proxy.starts_with("socks5://") {
                return Err("proxy: поддерживается только схема socks5://host:port".into());
            }
        }
        if tg.scan_limit == Some(0) {
            return Err("scan_limit должен быть больше нуля".into());
        }
        Ok(())
    }

    /// Resolve relative paths against the directory containing the config.
    pub fn resolve_paths(&self, config_dir: &Path) -> Paths {
        let data_dir = default_data_dir();
        let tg = &self.telegram;
        let library_dir = absolutize(config_dir, &self.library_dir);
        let session_path = tg
            .session_path
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| absolutize(config_dir, p))
            .unwrap_or_else(|| data_dir.join("session"));
        Paths {
            library_dir,
            session_path,
            log_file: data_dir.join("sync.log"),
            scan_limit: tg.scan_limit.unwrap_or(DEFAULT_SCAN_LIMIT),
            max_log_bytes: tg.max_log_bytes.unwrap_or(DEFAULT_MAX_LOG_BYTES),
        }
    }

    /// Resolve a path relative to the config directory (or current dir).
    pub fn resolve_relative(&self, config_dir: &Path, path: &Path) -> PathBuf {
        absolutize(config_dir, path)
    }

    pub fn proxy_url(&self) -> Option<String> {
        self.telegram
            .proxy
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
    }
}

/// Set owner-only permissions (0600) on Unix; no-op elsewhere.
pub fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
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
            telegram: TelegramConfig {
                api_id: 12345,
                api_hash: "0123456789abcdef0123456789abcdef".into(),
                channel: "@music".into(),
                ..TelegramConfig::default()
            },
            library_dir: PathBuf::from("library"),
            ..Config::default()
        }
    }

    #[test]
    fn validates_credentials_and_limits() {
        let mut cfg = sample();
        assert!(cfg.validate().is_ok());

        cfg.telegram.api_id = 0;
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.telegram.api_hash = "short".into();
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.telegram.channel = "  ".into();
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.telegram.interval_sec = 0;
        assert!(cfg.validate().is_err());
        cfg = sample();
        cfg.telegram.proxy = Some("http://127.0.0.1:8080".into());
        assert!(cfg.validate().is_err());
        cfg.telegram.proxy = Some("socks5://127.0.0.1:9050".into());
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn parses_sectioned_config() {
        let raw = r#"
library_dir = "library"

[telegram]
api_id = 12345
api_hash = "0123456789abcdef0123456789abcdef"
channel = "@music"
interval_sec = 900

[ai]
provider = "openai"
base_url = "https://api.openai.com/v1"
api_key = "placeholder"
model = "gpt-4o-mini"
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
        assert_eq!(cfg.telegram.api_id, 12345);
        assert_eq!(cfg.ai.provider, "openai");
        assert_eq!(cfg.ai.model, "gpt-4o-mini");
        assert_eq!(cfg.ai.batch_size, 25);
        assert_eq!(cfg.import.quality, AudioQuality::Kbps192);
        assert_eq!(cfg.import.yt_dlp_path(), "/usr/bin/yt-dlp");
        assert_eq!(cfg.ui.theme, Some(ThemeMode::System));
        assert_eq!(cfg.ui.show_covers, Some(false));
        assert_eq!(cfg.ui.track_end, Some(TrackEndBehavior::Stop));
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn legacy_flat_telegram_keys_are_migrated() {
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
        assert_eq!(cfg.telegram.api_id, 1);
        assert_eq!(cfg.telegram.channel, "@x");
        assert_eq!(cfg.telegram.interval_sec, 10);
        assert_eq!(cfg.ai.provider, DEFAULT_AI_PROVIDER);
        assert_eq!(cfg.ai.effective_base_url(), DEFAULT_AI_BASE_URL);
        assert_eq!(cfg.ai.effective_model(), DEFAULT_AI_MODEL);
        assert_eq!(cfg.import.quality, AudioQuality::Best);
        assert!(cfg.ai.batch_size == 30);
        assert_eq!(cfg.ai.clamped_batch_size(), 30);
        assert_eq!(cfg.import.yt_dlp_path(), "yt-dlp");
    }

    #[test]
    fn provider_defaults_resolve_urls_and_models() {
        let mut ai = AiConfig {
            provider: "ollama".into(),
            ..AiConfig::default()
        };
        assert_eq!(ai.effective_base_url(), "http://localhost:11434/v1");
        assert_eq!(ai.effective_model(), "llama3.2");
        assert!(!ai.provider_needs_key());
        assert!(ai.has_key());
        ai.provider = "openai".into();
        assert_eq!(ai.effective_base_url(), "https://api.openai.com/v1");
        assert_eq!(ai.effective_model(), "gpt-4o-mini");
        assert!(!ai.has_key());
        ai.base_url = "https://example.com/v1/".into();
        ai.model = "my-model".into();
        assert_eq!(ai.effective_base_url(), "https://example.com/v1");
        assert_eq!(ai.effective_model(), "my-model");
        assert_eq!(
            provider_defaults("openrouter").0,
            "https://openrouter.ai/api/v1"
        );
        assert_eq!(provider_label("tooken"), "tooken");
    }

    #[test]
    fn base_url_must_be_https_except_localhost() {
        assert!(validate_ai_base_url("https://api.openai.com/v1").is_ok());
        assert!(validate_ai_base_url("http://localhost:11434/v1").is_ok());
        assert!(validate_ai_base_url("http://127.0.0.1:8080/v1").is_ok());
        assert!(validate_ai_base_url("http://example.com/v1").is_err());
        assert!(validate_ai_base_url("ftp://example.com").is_err());
        assert!(validate_ai_base_url("").is_err());
    }

    #[test]
    fn masks_secrets_for_display() {
        assert_eq!(mask_secret("tc_live_abc123"), "tc_live_***");
        assert_eq!(mask_secret("sk-abcdef123456"), "sk-***");
        assert_eq!(mask_secret("plainkey123"), "plai***");
        assert_eq!(mask_secret("  "), "не задан");
        assert_eq!(mask_secret("ab"), "ab***");
    }

    #[test]
    fn env_key_takes_priority_over_config() {
        let var = "MINISPOT_TEST_KEY_PRIORITY";
        std::env::remove_var(var);
        let mut ai = AiConfig {
            api_key_env: var.into(),
            api_key: "from-config".into(),
            ..AiConfig::default()
        };
        assert_eq!(ai.resolved_api_key(), "from-config");
        std::env::set_var(var, "from-env");
        assert_eq!(ai.resolved_api_key(), "from-env");
        std::env::remove_var(var);
        ai.api_key.clear();
        assert_eq!(ai.resolved_api_key(), "");
    }

    #[test]
    fn channels_are_deduplicated_and_trimmed() {
        let tg = TelegramConfig {
            channel: " @one ".into(),
            channels: vec!["@two".into(), "@one".into(), "  ".into(), "@two".into()],
            ..TelegramConfig::default()
        };
        assert_eq!(tg.all_channels(), vec!["@one", "@two"]);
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
        cfg.telegram.channels = vec!["@two".into()];
        cfg.ai.api_key = "secret".into();
        cfg.import.quality = AudioQuality::Kbps320;
        cfg.ui.show_covers = Some(true);
        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let back = Config::parse(&text).expect("parse");
        assert_eq!(back, cfg);
        assert!(text.contains("[telegram]"));
        assert!(text.contains("api_hash"));
    }
}
