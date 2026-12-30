use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use directories::ProjectDirs;
use serde::Deserialize;

/// Default number of latest channel messages inspected per sync pass.
pub const DEFAULT_SCAN_LIMIT: usize = 1000;
/// Default log rotation threshold (5 MiB).
pub const DEFAULT_MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Contents of `config.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub api_id: i32,
    pub api_hash: String,
    pub channel: String,
    pub library_dir: PathBuf,
    pub interval_sec: u64,
    #[serde(default)]
    pub session_path: Option<PathBuf>,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub scan_limit: Option<usize>,
    #[serde(default)]
    pub max_log_bytes: Option<u64>,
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
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("не удалось прочитать конфиг {}", path.display()))?;
        let config: Config = toml::from_str(&raw)
            .with_context(|| format!("некорректный TOML в {}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        if self.api_id <= 0 {
            bail!("api_id должен быть положительным числом (получите на https://my.telegram.org)");
        }
        let hash = self.api_hash.trim();
        if hash.len() != 32 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!(
                "api_hash должен состоять из 32 hex-символов (получите на https://my.telegram.org)"
            );
        }
        if self.channel.trim().is_empty() {
            bail!("channel не может быть пустым");
        }
        if self.interval_sec == 0 {
            bail!("interval_sec должен быть больше нуля");
        }
        if self.library_dir.as_os_str().is_empty() {
            bail!("library_dir не может быть пустым");
        }
        if let Some(proxy) = &self.proxy {
            let proxy = proxy.trim();
            if !proxy.is_empty() && !proxy.starts_with("socks5://") {
                bail!("proxy: поддерживается только схема socks5://host:port");
            }
        }
        if self.scan_limit == Some(0) {
            bail!("scan_limit должен быть больше нуля");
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
            session_path: None,
            proxy: None,
            scan_limit: None,
            max_log_bytes: None,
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
    fn parses_example_config_and_resolves_relative_paths() {
        let raw = include_str!("../../../config.example.toml");
        let cfg: Config = toml::from_str(raw).expect("example config must parse");
        // Example values are placeholders, but parsing must work.
        assert_eq!(cfg.interval_sec, 900);
        let base = Path::new("/tmp/minispot-conf");
        let paths = cfg.resolve_paths(base);
        assert_eq!(paths.library_dir, base.join("library"));
        assert_eq!(paths.scan_limit, DEFAULT_SCAN_LIMIT);
        assert_eq!(paths.max_log_bytes, DEFAULT_MAX_LOG_BYTES);
        assert_eq!(paths.log_file, default_data_dir().join("sync.log"));
        assert!(paths.session_path.ends_with("session"));
    }

    #[test]
    fn absolute_paths_are_kept_and_session_override_is_relative_to_config() {
        let mut cfg = sample();
        cfg.library_dir = PathBuf::from("/srv/music");
        cfg.session_path = Some(PathBuf::from("state/session"));
        let paths = cfg.resolve_paths(Path::new("/etc/minispot"));
        assert_eq!(paths.library_dir, PathBuf::from("/srv/music"));
        assert_eq!(
            paths.session_path,
            PathBuf::from("/etc/minispot/state/session")
        );
    }
}
