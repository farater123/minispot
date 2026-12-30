//! Editable draft of the settings screen and conversion to/from `Config`.

use minispot_core::{AiConfig, AiKey, AudioQuality, Config, TrackEndBehavior, UserData};

use crate::app::App;

/// All fields of the settings screen as editable strings/values.
#[derive(Debug, Clone)]
pub struct SettingsDraft {
    // Telegram
    pub api_id: String,
    pub api_hash: String,
    pub channel: String,
    pub channels: Vec<String>,
    pub new_channel: String,
    pub interval_sec: String,
    // Telegram login (not persisted in config.toml)
    pub tg_phone: String,
    pub tg_code: String,
    pub tg_password: String,
    // Import
    pub yt_dlp: String,
    pub ffmpeg: String,
    pub quality: AudioQuality,
    pub spotify_client_id: String,
    pub spotify_client_secret: String,
    pub library_dir: String,
    pub cache_limit_mb: String,
    // AI
    pub ai_provider: String,
    pub ai_base_url: String,
    pub ai_api_key_env: String,
    pub ai_categorize_enabled: bool,
    pub ai_search_enabled: bool,
    pub ai_api_key: String,
    pub ai_model: String,
    pub ai_temperature: f32,
    pub ai_batch_size: String,
    pub ai_keys: Vec<AiKey>,
    pub new_key_name: String,
    pub new_key_value: String,
    // Appearance
    pub theme: minispot_core::ThemeMode,
    pub accent: String,
    pub font_scale: f32,
    pub show_covers: bool,
    // Player
    pub track_end: TrackEndBehavior,
    pub crossfade: bool,
    pub normalize_volume: bool,
    // Recommendations
    pub recs_enabled: bool,
    pub recs_external_enabled: bool,
    pub recs_refresh_hours: String,
    // Data
    pub export_path: String,
    pub import_path: String,
}

impl SettingsDraft {
    pub fn from_config(config: &Config, user: &UserData) -> Self {
        let ui = &config.ui;
        Self {
            api_id: if config.telegram.api_id > 0 {
                config.telegram.api_id.to_string()
            } else {
                String::new()
            },
            api_hash: config.telegram.api_hash.clone(),
            channel: config.telegram.channel.clone(),
            channels: config.telegram.channels.clone(),
            new_channel: String::new(),
            interval_sec: config.telegram.interval_sec.to_string(),
            tg_phone: String::new(),
            tg_code: String::new(),
            tg_password: String::new(),
            yt_dlp: config.import.yt_dlp.clone().unwrap_or_default(),
            ffmpeg: config.import.ffmpeg.clone().unwrap_or_default(),
            quality: config.import.quality,
            spotify_client_id: config.import.spotify_client_id.clone().unwrap_or_default(),
            spotify_client_secret: config
                .import
                .spotify_client_secret
                .clone()
                .unwrap_or_default(),
            library_dir: config.library_dir.display().to_string(),
            cache_limit_mb: config.import.cache_limit_mb.to_string(),
            ai_provider: config.ai.provider.clone(),
            ai_base_url: config.ai.base_url.clone(),
            ai_api_key_env: config.ai.api_key_env.clone(),
            ai_categorize_enabled: config.ai.categorize_enabled,
            ai_search_enabled: config.ai.search_enabled,
            ai_api_key: config.ai.api_key.clone(),
            ai_model: config.ai.model.clone(),
            ai_temperature: config.ai.temperature,
            ai_batch_size: config.ai.batch_size.to_string(),
            ai_keys: config.ai.keys.clone(),
            new_key_name: String::new(),
            new_key_value: String::new(),
            theme: ui.theme.unwrap_or(user.theme),
            accent: ui.accent.clone().unwrap_or_else(|| user.accent.clone()),
            font_scale: ui.font_size.unwrap_or(user.font_scale),
            show_covers: ui.show_covers.unwrap_or(user.show_covers),
            track_end: ui.track_end.unwrap_or(user.track_end),
            crossfade: ui.crossfade.unwrap_or(user.crossfade),
            normalize_volume: ui.normalize_volume.unwrap_or(user.normalize_volume),
            recs_enabled: config.recommendations.enabled,
            recs_external_enabled: config.recommendations.external_enabled,
            recs_refresh_hours: config.recommendations.refresh_hours.to_string(),
            export_path: String::new(),
            import_path: String::new(),
        }
    }

    /// Rebuild the full config from the draft, keeping unknown/unchanged
    /// Telegram fields that are not edited here.
    pub fn to_config(&self, base: &Config) -> Result<Config, String> {
        let mut config = base.clone();
        let api_id_text = self.api_id.trim();
        config.telegram.api_id = if api_id_text.is_empty() {
            0
        } else {
            api_id_text
                .parse::<i32>()
                .map_err(|_| "api_id должен быть числом".to_string())?
        };
        config.telegram.api_hash = self.api_hash.trim().to_string();
        config.telegram.channel = self.channel.trim().to_string();
        config.telegram.channels = self
            .channels
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        let interval_text = self.interval_sec.trim();
        config.telegram.interval_sec = if interval_text.is_empty() {
            900
        } else {
            interval_text
                .parse::<u64>()
                .map_err(|_| "interval_sec должен быть числом".to_string())?
        };
        if config.telegram.interval_sec == 0 {
            return Err("interval_sec должен быть больше нуля".to_string());
        }

        config.import.yt_dlp = non_empty(&self.yt_dlp);
        config.import.ffmpeg = non_empty(&self.ffmpeg);
        config.import.quality = self.quality;
        config.import.spotify_client_id = non_empty(&self.spotify_client_id);
        config.import.spotify_client_secret = non_empty(&self.spotify_client_secret);
        config.import.cache_limit_mb = self
            .cache_limit_mb
            .trim()
            .parse::<u64>()
            .unwrap_or(config.import.cache_limit_mb)
            .clamp(64, 102_400);
        let library_text = self.library_dir.trim();
        if library_text.is_empty() {
            return Err("Папка библиотеки не может быть пустой".to_string());
        }
        config.library_dir = std::path::PathBuf::from(library_text);

        let mut ai: AiConfig = base.ai.clone();
        ai.provider = if self.ai_provider.trim().is_empty() {
            "tooken".to_string()
        } else {
            self.ai_provider.trim().to_lowercase()
        };
        ai.base_url = self.ai_base_url.trim().to_string();
        ai.api_key_env = self.ai_api_key_env.trim().to_string();
        ai.api_key = self.ai_api_key.trim().to_string();
        ai.model = self.ai_model.trim().to_string();
        ai.categorize_enabled = self.ai_categorize_enabled;
        ai.search_enabled = self.ai_search_enabled;
        ai.temperature = if self.ai_temperature.is_finite() {
            self.ai_temperature.clamp(0.0, 2.0)
        } else {
            0.2
        };
        ai.batch_size = self
            .ai_batch_size
            .trim()
            .parse::<usize>()
            .unwrap_or(ai.batch_size)
            .clamp(20, 50);
        ai.keys = self.ai_keys.clone();
        config.ai = ai;

        config.ui.theme = Some(self.theme);
        config.ui.accent = Some(self.accent.trim().to_string());
        config.ui.font_size = Some(self.font_scale.clamp(0.8, 1.4));
        config.ui.show_covers = Some(self.show_covers);
        config.ui.track_end = Some(self.track_end);
        config.ui.crossfade = Some(self.crossfade);
        config.ui.normalize_volume = Some(self.normalize_volume);
        config.recommendations.enabled = self.recs_enabled;
        config.recommendations.external_enabled = self.recs_external_enabled;
        config.recommendations.refresh_hours = self
            .recs_refresh_hours
            .trim()
            .parse::<u64>()
            .unwrap_or(config.recommendations.refresh_hours)
            .clamp(1, 24);
        Ok(config)
    }

    /// Mark the key profile (or the main key) as broken after a balance or
    /// auth error.
    pub fn mark_key_status(&mut self, status: &str) {
        let key = self.ai_api_key.trim();
        let mut matched = false;
        for profile in &mut self.ai_keys {
            if !key.is_empty() && profile.api_key.trim() == key {
                profile.status = Some(status.to_string());
                matched = true;
            }
        }
        if !matched {
            // Remember the problem on a synthetic entry only if a named
            // profile already exists with the same key; otherwise the UI shows
            // the main-key warning banner.
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

impl App {
    /// Save the settings draft to `config.toml` and apply UI/player options
    /// immediately (no restart needed except for the library folder).
    /// Save only the Telegram fields of the draft into config.toml (used
    /// before login/check/sync so the child `sync` process sees them).
    pub fn save_telegram_draft(&mut self) -> Result<(), String> {
        let mut config = self.settings.to_config(&self.config)?;
        // The draft does not edit these; keep whatever is already saved.
        config.telegram.session_path = self.config.telegram.session_path.clone();
        config.telegram.proxy = self.config.telegram.proxy.clone();
        config.telegram.scan_limit = self.config.telegram.scan_limit;
        config.telegram.max_log_bytes = self.config.telegram.max_log_bytes;
        config.save(&self.config_path)?;
        self.config = config;
        Ok(())
    }

    /// Reload index.json from disk after an external sync/import.
    pub fn reload_library_from_disk(&mut self) {
        let root = self.library.root().to_path_buf();
        match minispot_core::Library::load(&root) {
            Ok(library) => {
                let count = library.tracks().len();
                self.library = library;
                let removed = self
                    .user
                    .prune_missing(|id| self.library.track(id).is_some());
                self.invalidate_view_cache();
                self.dirty = true;
                self.persist();
                self.notice(
                    format!("Библиотека обновлена: {count} треков (удалено ссылок: {removed})"),
                    false,
                );
            }
            Err(err) => log::warn!("не удалось перечитать index.json: {err}"),
        }
    }

    pub fn apply_settings(&mut self) {
        match self.settings.to_config(&self.config) {
            Ok(config) => {
                if let Err(err) = config.save(&self.config_path) {
                    self.notice(format!("Не удалось сохранить настройки: {err}"), true);
                    return;
                }
                let library_changed = config.library_dir != self.config.library_dir;
                self.config = config;
                self.user.theme = self.settings.theme;
                if crate::theme::parse_hex(&self.settings.accent).is_some() {
                    self.user.accent = self.settings.accent.trim().to_string();
                }
                self.user.font_scale = self.settings.font_scale.clamp(0.8, 1.4);
                self.user.show_covers = self.settings.show_covers;
                self.user.track_end = self.settings.track_end;
                self.user.crossfade = self.settings.crossfade;
                self.user.normalize_volume = self.settings.normalize_volume;
                self.theme_dirty = true;
                self.dirty = true;
                self.persist();
                self.settings = SettingsDraft::from_config(&self.config, &self.user);
                if !self.config.recommendations.enabled {
                    self.ai.recs_shelves.clear();
                } else {
                    self.ai.recs_initialized = false;
                }
                if library_changed {
                    self.notice(
                        "Настройки сохранены. Новая папка библиотеки применится после перезапуска",
                        false,
                    );
                } else {
                    self.notice("Настройки применены и сохранены", false);
                }
            }
            Err(err) => self.notice(err, true),
        }
    }

    /// Drop the settings draft and reload it from the saved config/profile.
    pub fn reset_settings_draft(&mut self) {
        self.settings = SettingsDraft::from_config(&self.config, &self.user);
        self.notice("Изменения сброшены", false);
    }

    /// Clear category assignments and the AI category cache.
    pub fn clear_category_cache(&mut self) {
        self.categories.clear();
        if let Err(err) = self.categories.save(&self.categories_path) {
            log::warn!("не удалось сохранить categories.json: {err}");
        }
        crate::ai_state::clear_category_cache_files(&self.categories_path, self.library.root());
        self.notice("Кэш категорий очищен", false);
    }

    /// Rebuild `index.json` from the audio files on disk.
    pub fn rebuild_library_index(&mut self) {
        let root = self.library.root().to_path_buf();
        match minispot_importers::rebuild_index(&root) {
            Ok(index) => {
                let count = index.len();
                self.library = minispot_core::Library::from_index(root, index);
                let removed = self
                    .user
                    .prune_missing(|id| self.library.track(id).is_some());
                if let Some(current) = self.current_id.clone() {
                    if self.library.track(&current).is_none() {
                        self.stop_playback_for_rebuild();
                    }
                }
                self.invalidate_view_cache();
                self.dirty = true;
                self.persist();
                self.notice(
                    format!("index.json пересоздан: {count} треков (удалено ссылок: {removed})"),
                    false,
                );
            }
            Err(err) => self.notice(format!("Не удалось пересоздать index.json: {err:#}"), true),
        }
    }

    fn stop_playback_for_rebuild(&mut self) {
        self.current_id = None;
        self.loaded_for = None;
    }

    fn resolve_data_path(&self, input: &str) -> std::path::PathBuf {
        let path = std::path::PathBuf::from(input.trim());
        if path.is_absolute() {
            path
        } else {
            self.config_dir.join(path)
        }
    }

    /// Copy `user_data.json` to the path from the draft.
    pub fn export_user_data(&mut self) {
        let input = self.settings.export_path.trim().to_string();
        if input.is_empty() {
            self.notice("Укажите путь для экспорта user_data.json", true);
            return;
        }
        let dest = self.resolve_data_path(&input);
        match std::fs::copy(&self.user_path, &dest) {
            Ok(bytes) => {
                self.notice(
                    format!(
                        "user_data.json экспортирован ({} байт) в {}",
                        bytes,
                        dest.display()
                    ),
                    false,
                );
            }
            Err(err) => self.notice(format!("Не удалось экспортировать: {err}"), true),
        }
    }

    /// Replace the profile with a `user_data.json` from the draft path.
    pub fn import_user_data(&mut self) {
        let input = self.settings.import_path.trim().to_string();
        if input.is_empty() {
            self.notice("Укажите путь к импортируемому user_data.json", true);
            return;
        }
        let src = self.resolve_data_path(&input);
        if !src.exists() {
            self.notice(format!("Файл не найден: {}", src.display()), true);
            return;
        }
        match minispot_core::UserData::load_or_default(&src) {
            Ok(mut data) => {
                data.prune_missing(|id| self.library.track(id).is_some());
                self.user = data;
                self.queue.shuffle = self.user.shuffle;
                self.queue.repeat = self.user.repeat;
                self.queue.set_items(self.user.queue.clone(), None);
                self.invalidate_view_cache();
                self.theme_dirty = true;
                self.dirty = true;
                self.persist();
                self.settings = SettingsDraft::from_config(&self.config, &self.user);
                self.notice("user_data.json импортирован", false);
            }
            Err(err) => self.notice(format!("Не удалось импортировать: {err}"), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minispot_core::ThemeMode;

    #[test]
    fn draft_roundtrips_through_config() {
        let base = Config::default();
        let user = UserData::default();
        let mut draft = SettingsDraft::from_config(&base, &user);
        draft.api_id = "123".into();
        draft.api_hash = "abc".into();
        draft.channel = "@music".into();
        draft.interval_sec = "600".into();
        draft.yt_dlp = "/opt/yt-dlp".into();
        draft.quality = AudioQuality::Kbps192;
        draft.ai_api_key = "  key  ".into();
        draft.ai_batch_size = "999".into();
        draft.theme = ThemeMode::System;
        draft.accent = "#FF0000".into();
        draft.font_scale = 5.0;
        draft.crossfade = true;
        draft.track_end = TrackEndBehavior::Stop;

        let config = draft.to_config(&base).expect("config");
        assert_eq!(config.telegram.api_id, 123);
        assert_eq!(config.telegram.channel, "@music");
        assert_eq!(config.telegram.interval_sec, 600);
        assert_eq!(config.import.yt_dlp.as_deref(), Some("/opt/yt-dlp"));
        assert_eq!(config.import.quality, AudioQuality::Kbps192);
        assert_eq!(config.ai.api_key, "key");
        assert_eq!(config.ai.batch_size, 50);
        assert_eq!(config.ui.theme, Some(ThemeMode::System));
        assert_eq!(config.ui.accent.as_deref(), Some("#FF0000"));
        assert_eq!(config.ui.font_size, Some(1.4));
        assert_eq!(config.ui.crossfade, Some(true));
        assert_eq!(config.ui.track_end, Some(TrackEndBehavior::Stop));

        let restored = SettingsDraft::from_config(&config, &user);
        assert_eq!(restored.theme, ThemeMode::System);
        assert_eq!(restored.font_scale, 1.4);
        assert!(restored.crossfade);
    }

    #[test]
    fn invalid_numbers_are_rejected() {
        let base = Config::default();
        let user = UserData::default();
        let mut draft = SettingsDraft::from_config(&base, &user);
        draft.api_id = "abc".into();
        assert!(draft.to_config(&base).is_err());
        draft.api_id = String::new();
        draft.interval_sec = "0".into();
        assert!(draft.to_config(&base).is_err());
        draft.interval_sec = "900".into();
        draft.library_dir = "  ".into();
        assert!(draft.to_config(&base).is_err());
    }

    #[test]
    fn marks_matching_key_profile_status() {
        let mut draft = SettingsDraft::from_config(&Config::default(), &UserData::default());
        draft.ai_api_key = "k1".into();
        draft.ai_keys = vec![AiKey {
            name: "main".into(),
            api_key: "k1".into(),
            base_url: None,
            model: None,
            status: None,
        }];
        draft.mark_key_status("баланс закончился");
        assert_eq!(
            draft.ai_keys[0].status.as_deref(),
            Some("баланс закончился")
        );
    }
}
