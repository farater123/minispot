use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::TrackEndBehavior;
use crate::playlist::Playlist;
use crate::queue::RepeatMode;
use crate::{storage, CoreError, HISTORY_LIMIT};

/// Colour theme of the player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    /// Follow the operating system (falls back to dark when unknown).
    System,
}

/// Field used to sort track lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Title,
    Artist,
    AddedAt,
    Duration,
}

/// One listening history record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub track_id: String,
    /// Unix timestamp (seconds) when the track was started.
    pub played_at: i64,
    /// How long the track was played, in seconds.
    #[serde(default)]
    pub played_secs: u32,
}

/// Persistent player profile stored in `user_data.json`.
///
/// Everything here is local: playlists, likes, history, playback position,
/// volume, theme and the playback queue with its shuffle/repeat settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserData {
    pub version: u32,
    pub playlists: Vec<Playlist>,
    pub likes: Vec<String>,
    pub history: VecDeque<HistoryEntry>,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub theme: ThemeMode,
    /// Accent colour as `#RRGGBB`.
    pub accent: String,
    /// Last played track id and its position in seconds.
    pub last_track_id: Option<String>,
    pub last_position_secs: f64,
    /// Last visible view (library / favourites / history / playlist id).
    pub last_view: Option<String>,
    pub queue: Vec<String>,
    pub sort: SortKey,
    pub sort_desc: bool,
    /// Interface scale (0.8..=1.4); 1.0 = normal.
    #[serde(default = "default_font_scale")]
    pub font_scale: f32,
    #[serde(default = "default_true")]
    pub show_covers: bool,
    #[serde(default)]
    pub track_end: TrackEndBehavior,
    #[serde(default)]
    pub crossfade: bool,
    #[serde(default)]
    pub normalize_volume: bool,
}

fn default_font_scale() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

impl Default for UserData {
    fn default() -> Self {
        Self {
            version: 1,
            playlists: Vec::new(),
            likes: Vec::new(),
            history: VecDeque::new(),
            volume: 0.8,
            shuffle: false,
            repeat: RepeatMode::Off,
            theme: ThemeMode::Dark,
            accent: "#1DB954".to_string(),
            last_track_id: None,
            last_position_secs: 0.0,
            last_view: None,
            queue: Vec::new(),
            sort: SortKey::Title,
            sort_desc: false,
            font_scale: 1.0,
            show_covers: true,
            track_end: TrackEndBehavior::Next,
            crossfade: false,
            normalize_volume: false,
        }
    }
}

impl UserData {
    /// Load `user_data.json`; a missing file yields defaults.
    pub fn load_or_default(path: &Path) -> Result<Self, CoreError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut data: Self = storage::read_json(path)?;
        data.sanitize();
        Ok(data)
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        storage::write_json_atomic(path, self)
    }

    /// Clamp values that could have been edited by hand or come from an older
    /// version.
    pub fn sanitize(&mut self) {
        if !self.volume.is_finite() {
            self.volume = 0.8;
        }
        self.volume = self.volume.clamp(0.0, 1.0);
        if !self.last_position_secs.is_finite() || self.last_position_secs < 0.0 {
            self.last_position_secs = 0.0;
        }
        if self.accent.len() != 7 || !self.accent.starts_with('#') {
            self.accent = "#1DB954".to_string();
        }
        if !self.font_scale.is_finite() {
            self.font_scale = 1.0;
        }
        self.font_scale = self.font_scale.clamp(0.8, 1.4);
        if self.history.len() > HISTORY_LIMIT {
            self.history.truncate(HISTORY_LIMIT);
        }
        // Remove duplicate playlist ids and likes while keeping order.
        let mut seen_ids = std::collections::HashSet::new();
        self.playlists.retain(|p| seen_ids.insert(p.id.clone()));
        let mut seen_likes = std::collections::HashSet::new();
        self.likes
            .retain(|id| !id.is_empty() && seen_likes.insert(id.clone()));
    }

    // ----- playlists -------------------------------------------------------

    pub fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn playlist_mut(&mut self, id: &str) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|p| p.id == id)
    }

    /// Create a playlist with the given id and return it.
    pub fn create_playlist(
        &mut self,
        id: impl Into<String>,
        name: &str,
        now: i64,
    ) -> Result<&Playlist, CoreError> {
        let playlist = Playlist::new(id, name, now)?;
        let id = playlist.id.clone();
        self.playlists.push(playlist);
        self.playlists
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| CoreError::PlaylistNotFound(id.clone()))
    }

    pub fn rename_playlist(&mut self, id: &str, name: &str) -> Result<(), CoreError> {
        let playlist = self
            .playlists
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| CoreError::PlaylistNotFound(id.to_string()))?;
        playlist.rename(name)
    }

    /// Delete a playlist. Returns `true` if it existed.
    pub fn delete_playlist(&mut self, id: &str) -> bool {
        let before = self.playlists.len();
        self.playlists.retain(|p| p.id != id);
        self.playlists.len() != before
    }

    pub fn add_to_playlist(
        &mut self,
        playlist_id: &str,
        track_id: &str,
    ) -> Result<bool, CoreError> {
        let playlist = self
            .playlists
            .iter_mut()
            .find(|p| p.id == playlist_id)
            .ok_or_else(|| CoreError::PlaylistNotFound(playlist_id.to_string()))?;
        Ok(playlist.add_track(track_id))
    }

    pub fn remove_from_playlist(
        &mut self,
        playlist_id: &str,
        track_id: &str,
    ) -> Result<bool, CoreError> {
        let playlist = self
            .playlists
            .iter_mut()
            .find(|p| p.id == playlist_id)
            .ok_or_else(|| CoreError::PlaylistNotFound(playlist_id.to_string()))?;
        Ok(playlist.remove_track(track_id))
    }

    // ----- likes -----------------------------------------------------------

    pub fn is_liked(&self, track_id: &str) -> bool {
        self.likes.iter().any(|id| id == track_id)
    }

    /// Toggle the like flag, returning the new state.
    pub fn toggle_like(&mut self, track_id: &str) -> bool {
        if let Some(pos) = self.likes.iter().position(|id| id == track_id) {
            self.likes.remove(pos);
            false
        } else if track_id.is_empty() {
            false
        } else {
            self.likes.push(track_id.to_string());
            true
        }
    }

    // ----- history ---------------------------------------------------------

    /// Record the start of playback. A track appears at most once in the
    /// history: replaying it moves it to the front and refreshes the timestamp.
    pub fn record_play(&mut self, track_id: &str, played_at: i64) {
        if track_id.is_empty() {
            return;
        }
        self.history.retain(|entry| entry.track_id != track_id);
        self.history.push_front(HistoryEntry {
            track_id: track_id.to_string(),
            played_at,
            played_secs: 0,
        });
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop_back();
        }
    }

    /// Remember how long the current track has been playing (updates the most
    /// recent history entry for it).
    pub fn update_played_secs(&mut self, track_id: &str, secs: u32) {
        if let Some(entry) = self.history.iter_mut().find(|e| e.track_id == track_id) {
            entry.played_secs = secs;
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    // ----- maintenance -----------------------------------------------------

    /// Drop references to tracks that are no longer in the library (after a
    /// re-sync that removed files). Returns the number of removed references.
    pub fn prune_missing(&mut self, exists: impl Fn(&str) -> bool) -> usize {
        let mut removed = 0;
        for playlist in &mut self.playlists {
            removed += playlist.retain_existing(&exists);
        }
        let before = self.likes.len();
        self.likes.retain(|id| exists(id));
        removed += before - self.likes.len();
        let before = self.queue.len();
        self.queue.retain(|id| exists(id));
        removed += before - self.queue.len();
        let before = self.history.len();
        self.history.retain(|entry| exists(&entry.track_id));
        removed += before - self.history.len();
        if self.last_track_id.as_deref().is_some_and(|id| !exists(id)) {
            self.last_track_id = None;
            self.last_position_secs = 0.0;
            removed += 1;
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let data = UserData::default();
        assert_eq!(data.volume, 0.8);
        assert_eq!(data.theme, ThemeMode::Dark);
        assert_eq!(data.accent, "#1DB954");
        assert_eq!(data.repeat, RepeatMode::Off);
        assert!(!data.shuffle);
        assert!(data.playlists.is_empty());
    }

    #[test]
    fn playlist_crud() {
        let mut data = UserData::default();
        data.create_playlist("p1", "Favourites", 100)
            .expect("create");
        data.create_playlist("p2", "Drive", 101).expect("create");
        assert!(data.rename_playlist("p2", "Night drive").is_ok());
        assert_eq!(
            data.playlist("p2").map(|p| p.name.as_str()),
            Some("Night drive")
        );

        assert!(data.add_to_playlist("p1", "t1").expect("add"));
        assert!(!data.add_to_playlist("p1", "t1").expect("duplicate"));
        assert!(data.add_to_playlist("p1", "t2").expect("add"));
        assert_eq!(data.playlist("p1").expect("p1").tracks, ["t1", "t2"]);

        assert!(data.remove_from_playlist("p1", "t1").expect("remove"));
        assert_eq!(data.playlist("p1").expect("p1").tracks, ["t2"]);

        assert!(matches!(
            data.rename_playlist("missing", "x"),
            Err(CoreError::PlaylistNotFound(_))
        ));
        assert!(matches!(
            data.add_to_playlist("missing", "t"),
            Err(CoreError::PlaylistNotFound(_))
        ));
        assert!(matches!(
            data.create_playlist("p3", "  ", 0),
            Err(CoreError::EmptyPlaylistName)
        ));
        assert!(data.delete_playlist("p1"));
        assert!(!data.delete_playlist("p1"));
        assert!(data.playlist("p1").is_none());
    }

    #[test]
    fn likes_toggle() {
        let mut data = UserData::default();
        assert!(data.toggle_like("t1"));
        assert!(data.is_liked("t1"));
        assert!(!data.toggle_like("t1"));
        assert!(!data.is_liked("t1"));
        assert!(!data.toggle_like(""), "empty id is not liked");
    }

    #[test]
    fn history_is_newest_first_deduplicated_and_limited() {
        let mut data = UserData::default();
        data.record_play("a", 10);
        data.record_play("b", 20);
        data.record_play("b", 25); // same track again: merge
        data.record_play("a", 30);
        let ids: Vec<&str> = data.history.iter().map(|e| e.track_id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(data.history[0].played_at, 30);

        for i in 0..(HISTORY_LIMIT + 10) {
            data.record_play(&format!("t{i}"), i as i64);
        }
        assert_eq!(data.history.len(), HISTORY_LIMIT);
        data.update_played_secs(&format!("t{}", HISTORY_LIMIT + 9), 42);
        assert_eq!(data.history.front().expect("front").played_secs, 42);
        data.clear_history();
        assert!(data.history.is_empty());
    }

    #[test]
    fn json_roundtrip_and_missing_fields() {
        let mut data = UserData::default();
        data.create_playlist("p", "Mix", 1).expect("create");
        data.add_to_playlist("p", "t1").expect("add");
        data.toggle_like("t1");
        data.record_play("t1", 100);
        data.volume = 0.42;
        data.last_track_id = Some("t1".into());
        data.last_position_secs = 61.5;

        let json = serde_json::to_string(&data).expect("serialize");
        let decoded: UserData = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, data);

        // Older/partial profiles fall back to defaults for missing fields.
        let partial: UserData = serde_json::from_str(r#"{"volume":0.3}"#).expect("partial");
        assert_eq!(partial.volume, 0.3);
        assert_eq!(partial.theme, ThemeMode::Dark);
        assert!(partial.playlists.is_empty());
    }

    #[test]
    fn sanitize_clamps_invalid_values() {
        let mut data = UserData {
            volume: f32::NAN,
            last_position_secs: -5.0,
            accent: "green".into(),
            likes: vec!["a".into(), "a".into(), String::new()],
            ..UserData::default()
        };
        data.sanitize();
        assert_eq!(data.volume, 0.8);
        assert_eq!(data.last_position_secs, 0.0);
        assert_eq!(data.accent, "#1DB954");
        assert_eq!(data.likes, ["a"]);
        data.volume = 3.0;
        data.sanitize();
        assert_eq!(data.volume, 1.0);
    }

    #[test]
    fn prune_missing_cleans_all_references() {
        let mut data = UserData::default();
        data.create_playlist("p", "Mix", 0).expect("create");
        data.add_to_playlist("p", "keep").expect("add");
        data.add_to_playlist("p", "gone").expect("add");
        data.toggle_like("gone");
        data.toggle_like("keep");
        data.record_play("gone", 1);
        data.record_play("keep", 2);
        data.queue = vec!["gone".into(), "keep".into()];
        data.last_track_id = Some("gone".into());
        data.last_position_secs = 12.0;

        let removed = data.prune_missing(|id| id == "keep");
        assert_eq!(removed, 5);
        assert_eq!(data.playlist("p").expect("p").tracks, ["keep"]);
        assert_eq!(data.likes, ["keep"]);
        assert_eq!(data.queue, ["keep"]);
        assert_eq!(data.history.len(), 1);
        assert_eq!(data.history[0].track_id, "keep");
        assert!(data.last_track_id.is_none());
        assert_eq!(data.last_position_secs, 0.0);
    }

    #[test]
    fn load_missing_file_returns_default_and_save_roundtrips() {
        let dir = std::env::temp_dir().join(format!("minispot-userdata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("user_data.json");
        let mut data = UserData::load_or_default(&path).expect("missing file");
        assert_eq!(data, UserData::default());
        data.volume = 0.25;
        data.save(&path).expect("save");
        let loaded = UserData::load_or_default(&path).expect("load");
        assert_eq!(loaded.volume, 0.25);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
