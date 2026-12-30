use serde::{Deserialize, Serialize};

use crate::CoreError;

/// A user playlist: an ordered list of track ids with an optional description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub created_at: i64,
}

impl Playlist {
    /// Create a playlist; the name is trimmed and must not be empty.
    pub fn new(id: impl Into<String>, name: &str, created_at: i64) -> Result<Self, CoreError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(CoreError::EmptyPlaylistName);
        }
        Ok(Self {
            id: id.into(),
            name: name.to_string(),
            tracks: Vec::new(),
            created_at,
        })
    }

    /// Rename the playlist. Returns an error for an empty name.
    pub fn rename(&mut self, name: &str) -> Result<(), CoreError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(CoreError::EmptyPlaylistName);
        }
        self.name = name.to_string();
        Ok(())
    }

    /// Append a track unless it is already in the playlist.
    /// Returns `true` when the playlist changed.
    pub fn add_track(&mut self, track_id: &str) -> bool {
        if track_id.is_empty() || self.tracks.iter().any(|id| id == track_id) {
            return false;
        }
        self.tracks.push(track_id.to_string());
        true
    }

    /// Remove the first occurrence of a track. Returns `true` if removed.
    pub fn remove_track(&mut self, track_id: &str) -> bool {
        if let Some(pos) = self.tracks.iter().position(|id| id == track_id) {
            self.tracks.remove(pos);
            true
        } else {
            false
        }
    }

    /// Move a track from `from` to `to` (both are indices in the current list,
    /// `to` is interpreted after the item has been lifted). Out-of-range
    /// indices are ignored. Returns `true` if the order changed.
    pub fn move_track(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tracks.len() || to >= self.tracks.len() || from == to {
            return false;
        }
        let item = self.tracks.remove(from);
        self.tracks.insert(to, item);
        true
    }

    /// Move a track directly before or after another track (used by
    /// drag-and-drop, where the cursor points at a neighbouring row).
    pub fn move_track_relative(&mut self, from: usize, target: usize, after: bool) -> bool {
        if from >= self.tracks.len() || target >= self.tracks.len() || from == target {
            return false;
        }
        let to = if after {
            if from < target {
                target
            } else {
                target + 1
            }
        } else if from < target {
            target - 1
        } else {
            target
        };
        self.move_track(from, to)
    }

    /// Drop ids that no longer exist in the library. Returns the number of
    /// removed entries.
    pub fn retain_existing(&mut self, exists: impl Fn(&str) -> bool) -> usize {
        let before = self.tracks.len();
        self.tracks.retain(|id| exists(id));
        before - self.tracks.len()
    }

    /// Position of a track in the playlist, if present.
    pub fn position(&self, track_id: &str) -> Option<usize> {
        self.tracks.iter().position(|id| id == track_id)
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist() -> Playlist {
        let mut p = Playlist::new("p1", "  Road trip  ", 10).expect("create");
        assert_eq!(p.name, "Road trip");
        for id in ["a", "b", "c", "d"] {
            assert!(p.add_track(id));
        }
        p
    }

    #[test]
    fn create_and_rename_validate_name() {
        assert!(matches!(
            Playlist::new("p", "   ", 0),
            Err(CoreError::EmptyPlaylistName)
        ));
        let mut p = Playlist::new("p", "Old", 0).expect("create");
        p.rename(" New ").expect("rename");
        assert_eq!(p.name, "New");
        assert!(matches!(p.rename(""), Err(CoreError::EmptyPlaylistName)));
        assert_eq!(p.name, "New");
    }

    #[test]
    fn add_and_remove_are_deduplicated() {
        let mut p = playlist();
        assert_eq!(p.tracks, ["a", "b", "c", "d"]);
        assert!(!p.add_track("b"), "duplicates are rejected");
        assert!(!p.add_track(""));
        assert!(p.remove_track("c"));
        assert!(!p.remove_track("c"));
        assert_eq!(p.tracks, ["a", "b", "d"]);
    }

    #[test]
    fn move_track_changes_order() {
        let mut p = playlist();
        assert!(p.move_track(0, 2));
        assert_eq!(p.tracks, ["b", "c", "a", "d"]);
        assert!(p.move_track(3, 0));
        assert_eq!(p.tracks, ["d", "b", "c", "a"]);
        assert!(!p.move_track(0, 0));
        assert!(!p.move_track(9, 0));
        assert!(!p.move_track(0, 9));
        assert_eq!(p.tracks, ["d", "b", "c", "a"]);
    }

    #[test]
    fn move_relative_matches_drag_and_drop_semantics() {
        // Drag "a" (0) down onto "c" (2), lower half => after c.
        let mut p = playlist();
        assert!(p.move_track_relative(0, 2, true));
        assert_eq!(p.tracks, ["b", "c", "a", "d"]);

        // Drag "d" (3) up onto "b" (0), upper half => before b.
        let mut p = playlist();
        assert!(p.move_track_relative(3, 0, false));
        assert_eq!(p.tracks, ["d", "a", "b", "c"]);

        // Moving onto itself is a no-op.
        let mut p = playlist();
        assert!(!p.move_track_relative(2, 2, true));
        assert_eq!(p.tracks, ["a", "b", "c", "d"]);
    }

    #[test]
    fn retain_existing_drops_stale_ids() {
        let mut p = playlist();
        let removed = p.retain_existing(|id| id == "a" || id == "d");
        assert_eq!(removed, 2);
        assert_eq!(p.tracks, ["a", "d"]);
        assert_eq!(p.position("d"), Some(1));
        assert_eq!(p.position("b"), None);
    }

    #[test]
    fn json_roundtrip_with_defaults() {
        let json = r#"{"id":"p","name":"Mix"}"#;
        let p: Playlist = serde_json::from_str(json).expect("parse");
        assert!(p.tracks.is_empty());
        assert_eq!(p.created_at, 0);

        let encoded = serde_json::to_string(&playlist()).expect("encode");
        let decoded: Playlist = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(decoded, playlist());
    }
}
