use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::track::Track;
use crate::{storage, CoreError};

/// The on-disk library index. Serializes as a plain JSON array of tracks, which
/// is the format written by `sync` and read by `player`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Index(pub Vec<Track>);

impl Index {
    pub fn new(tracks: Vec<Track>) -> Self {
        Self(tracks)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Track> {
        self.0.iter()
    }

    pub fn tracks(&self) -> &[Track] {
        &self.0
    }

    pub fn tracks_mut(&mut self) -> &mut Vec<Track> {
        &mut self.0
    }

    pub fn into_vec(self) -> Vec<Track> {
        self.0
    }

    /// Parse an index from a JSON string. Used by tests and import tools.
    pub fn from_json_str(json: &str) -> Result<Self, CoreError> {
        serde_json::from_str(json).map_err(|source| CoreError::Json {
            path: PathBuf::from("<memory>"),
            source,
        })
    }

    /// Load `index.json` from disk. A missing file is an error; callers that
    /// want an empty library should check for existence first.
    pub fn load(path: &Path) -> Result<Self, CoreError> {
        storage::read_json(path)
    }

    /// Atomically write the index as pretty JSON.
    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        storage::write_json_atomic(path, &self.0)
    }

    pub fn find(&self, id: &str) -> Option<&Track> {
        self.0.iter().find(|track| track.id == id)
    }

    pub fn find_by_msg_id(&self, tg_msg_id: i64) -> Option<&Track> {
        self.0.iter().find(|track| track.tg_msg_id == tg_msg_id)
    }

    pub fn contains_msg_id(&self, tg_msg_id: i64) -> bool {
        self.find_by_msg_id(tg_msg_id).is_some()
    }

    pub fn find_by_source_url(&self, source_url: &str) -> Option<&Track> {
        let url = source_url.trim();
        if url.is_empty() {
            return None;
        }
        self.0.iter().find(|track| {
            track
                .source_url
                .as_deref()
                .is_some_and(|existing| existing.trim() == url)
        })
    }

    pub fn find_by_hash(&self, hash: &str) -> Option<&Track> {
        let hash = hash.trim();
        if hash.is_empty() {
            return None;
        }
        self.0
            .iter()
            .find(|track| track.content_hash.as_deref() == Some(hash))
    }

    /// Find an existing track that represents the same recording: by id,
    /// Telegram message id, source URL or content hash.
    pub fn find_duplicate(&self, track: &Track) -> Option<&Track> {
        if let Some(found) = self.find(&track.id) {
            return Some(found);
        }
        if track.tg_msg_id != 0 {
            if let Some(found) = self.find_by_msg_id(track.tg_msg_id) {
                return Some(found);
            }
        }
        if let Some(url) = track.source_url.as_deref() {
            if let Some(found) = self.find_by_source_url(url) {
                return Some(found);
            }
        }
        if let Some(hash) = track.content_hash.as_deref() {
            if let Some(found) = self.find_by_hash(hash) {
                return Some(found);
            }
        }
        None
    }

    /// Insert a track unless an equivalent recording already exists. Returns
    /// `true` when the track was added.
    pub fn insert_dedup(&mut self, track: Track) -> bool {
        if self.find_duplicate(&track).is_some() {
            return false;
        }
        self.0.push(track);
        true
    }

    /// Insert a track, replacing an existing entry with the same `id` or the
    /// same Telegram message id. Returns `true` if an existing entry was
    /// replaced and `false` if the track was appended.
    pub fn upsert(&mut self, track: Track) -> bool {
        if let Some(existing) = self.0.iter_mut().find(|item| {
            item.id == track.id || (track.tg_msg_id != 0 && item.tg_msg_id == track.tg_msg_id)
        }) {
            *existing = track;
            true
        } else {
            self.0.push(track);
            false
        }
    }
}

/// Library root plus the parsed index.
#[derive(Debug, Clone)]
pub struct Library {
    root: PathBuf,
    index: Index,
}

impl Library {
    /// Load `<root>/index.json`. A missing index is reported as an I/O error.
    pub fn load(root: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let root = root.into();
        let index = Index::load(&root.join("index.json"))?;
        Ok(Self { root, index })
    }

    /// Build a library from an already parsed index (useful for tests).
    pub fn from_index(root: impl Into<PathBuf>, index: Index) -> Self {
        Self {
            root: root.into(),
            index,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    pub fn index_mut(&mut self) -> &mut Index {
        &mut self.index
    }

    pub fn tracks(&self) -> &[Track] {
        self.index.tracks()
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.index.find(id)
    }

    /// Absolute path to the audio file.
    pub fn audio_path(&self, track: &Track) -> PathBuf {
        self.root.join(&track.path)
    }

    /// Absolute path to the cover image, if the track has one.
    pub fn cover_path(&self, track: &Track) -> Option<PathBuf> {
        track
            .cover_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(|p| self.root.join(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {
        "id": "tg_1",
        "title": "Windowlicker",
        "artist": "Aphex Twin",
        "album": "Windowlicker",
        "duration": 366,
        "path": "audio/tg_1_windowlicker.mp3",
        "cover_path": "covers/tg_1.jpg",
        "added_at": 1700000000,
        "tg_msg_id": 1
      },
      {
        "id": "tg_2",
        "title": "Clocks",
        "artist": "Coldplay",
        "album": null,
        "duration": 320,
        "path": "audio/tg_2_clocks.flac",
        "cover_path": null,
        "added_at": 1700000100,
        "tg_msg_id": 2
      }
    ]"#;

    #[test]
    fn parses_index_json_array() {
        let index = Index::from_json_str(SAMPLE).expect("valid index");
        assert_eq!(index.len(), 2);
        let first = index.find("tg_1").expect("first track");
        assert_eq!(first.title, "Windowlicker");
        assert_eq!(first.artist, "Aphex Twin");
        assert_eq!(first.album.as_deref(), Some("Windowlicker"));
        assert_eq!(first.duration, 366);
        assert_eq!(first.cover_path.as_deref(), Some("covers/tg_1.jpg"));
        assert_eq!(first.tg_msg_id, 1);
        assert!(index.contains_msg_id(2));
        assert!(index.find("tg_2").expect("second").album.is_none());
    }

    #[test]
    fn missing_optional_fields_get_defaults() {
        let index = Index::from_json_str(r#"[{"id":"x","path":"audio/x.ogg"}]"#)
            .expect("minimal track should parse");
        let track = index.find("x").expect("track");
        assert_eq!(track.title, "");
        assert_eq!(track.artist, "");
        assert_eq!(track.duration, 0);
        assert_eq!(track.added_at, 0);
        assert_eq!(track.tg_msg_id, 0);
        assert_eq!(track.display_title(), "Без названия");
    }

    #[test]
    fn malformed_index_is_an_error() {
        let err = Index::from_json_str(r#"{"not":"an array"}"#).unwrap_err();
        assert!(matches!(err, CoreError::Json { .. }));
        let err = Index::from_json_str(r#"[{"id":"x"}]"#).unwrap_err();
        assert!(matches!(err, CoreError::Json { .. }));
    }

    #[test]
    fn roundtrip_through_disk_keeps_the_array_format() {
        let dir = std::env::temp_dir().join(format!("minispot-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("index.json");

        let index = Index::from_json_str(SAMPLE).expect("sample");
        index.save(&path).expect("save");
        let raw = std::fs::read_to_string(&path).expect("read raw");
        assert!(
            raw.trim_start().starts_with('['),
            "index must stay a JSON array"
        );

        let loaded = Index::load(&path).expect("load");
        assert_eq!(loaded, index);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_deduplicates_by_id_and_message_id() {
        let mut index = Index::from_json_str(SAMPLE).expect("sample");
        let mut updated = index.find("tg_1").expect("track").clone();
        updated.title = "Windowlicker (Remaster)".into();
        assert!(index.upsert(updated));
        assert_eq!(index.len(), 2);
        assert_eq!(
            index.find("tg_1").expect("track").title,
            "Windowlicker (Remaster)"
        );

        let duplicate_msg = Track {
            id: "different-id".into(),
            title: "Duplicate".into(),
            artist: String::new(),
            album: None,
            duration: 0,
            path: "audio/dup.mp3".into(),
            cover_path: None,
            added_at: 0,
            tg_msg_id: 2,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        };
        assert!(index.upsert(duplicate_msg));
        assert_eq!(index.len(), 2);
        assert!(index.find("different-id").is_some());
        assert!(index.find("tg_2").is_none());
    }

    #[test]
    fn deduplicates_by_source_url_and_hash() {
        let mut index = Index::default();
        let mut track = Track {
            id: "yt_1".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            duration: 100,
            path: "audio/yt_1.m4a".into(),
            cover_path: None,
            added_at: 1,
            tg_msg_id: 0,
            source: Some("youtube".into()),
            source_url: Some("https://youtu.be/abc".into()),
            content_hash: Some("hash-a".into()),
            cached_path: None,
            stream_headers: None,
        };
        assert!(index.insert_dedup(track.clone()));
        assert!(!index.insert_dedup(track.clone()));

        let mut same_url = track.clone();
        same_url.id = "yt_2".into();
        same_url.content_hash = Some("hash-b".into());
        assert!(!index.insert_dedup(same_url));

        let mut same_hash = track.clone();
        same_hash.id = "yt_3".into();
        same_hash.source_url = Some("https://youtu.be/other".into());
        assert!(!index.insert_dedup(same_hash));

        track.id = "yt_4".into();
        track.source_url = Some("https://youtu.be/new".into());
        track.content_hash = Some("hash-c".into());
        assert!(index.insert_dedup(track));
        assert_eq!(index.len(), 2);
        assert!(index.find_by_hash("hash-c").is_some());
        assert!(index.find_by_source_url("https://youtu.be/new").is_some());
    }

    #[test]
    fn library_resolves_relative_paths() {
        let index = Index::from_json_str(SAMPLE).expect("sample");
        let library = Library::from_index("/music/lib", index);
        let track = library.track("tg_1").expect("track");
        assert_eq!(
            library.audio_path(track),
            PathBuf::from("/music/lib/audio/tg_1_windowlicker.mp3")
        );
        assert_eq!(
            library.cover_path(track),
            Some(PathBuf::from("/music/lib/covers/tg_1.jpg"))
        );
        let second = library.track("tg_2").expect("track");
        assert_eq!(library.cover_path(second), None);
    }
}
