use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result};
use minispot_core::{Index, Library};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Audio extensions the player is expected to handle.
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac"];

/// Persistent sync bookkeeping stored in `<library>/.sync_state.json`.
///
/// The public index keeps only the documented track fields; file hashes and
/// skipped duplicate message ids live here.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SyncState {
    /// SHA-256 (lowercase hex) -> track id.
    #[serde(default)]
    hashes: BTreeMap<String, String>,
    /// Message ids skipped because their content was a duplicate.
    #[serde(default)]
    skipped_msg_ids: BTreeSet<i64>,
}

impl SyncState {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read(path)
            .with_context(|| format!("не удалось прочитать {}", path.display()))?;
        serde_json::from_slice(&raw).with_context(|| format!("повреждён {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)
            .with_context(|| format!("не удалось записать {}", tmp.display()))?;
        #[cfg(windows)]
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        std::fs::rename(&tmp, path)
            .with_context(|| format!("не удалось сохранить {}", path.display()))?;
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty() && self.skipped_msg_ids.is_empty()
    }

    pub fn knows_hash(&self, hash: &str) -> bool {
        self.hashes.contains_key(hash)
    }

    pub fn record_hash(&mut self, hash: &str, track_id: &str) {
        self.hashes.insert(hash.to_string(), track_id.to_string());
    }

    /// Forget the hash associated with a track that disappeared from the index.
    pub fn remove_track(&mut self, track_id: &str) {
        self.hashes.retain(|_, id| id != track_id);
    }

    pub fn skip_msg(&mut self, msg_id: i64) {
        self.skipped_msg_ids.insert(msg_id);
    }

    pub fn is_skipped_msg(&self, msg_id: i64) -> bool {
        self.skipped_msg_ids.contains(&msg_id)
    }

    pub fn tracked_hashes(&self) -> usize {
        self.hashes.len()
    }

    /// Recompute hashes for every track already present in the index. This
    /// heals a lost `.sync_state.json` and keeps content dedup effective.
    pub fn rebuild_from_library(&mut self, library: &Library) -> Result<()> {
        for track in library.tracks() {
            let path = library.audio_path(track);
            if !path.is_file() {
                continue;
            }
            let hash = sha256_file(&path)?;
            self.record_hash(&hash, &track.id);
        }
        Ok(())
    }

    /// Convenience wrapper used by `main` when the state file is missing.
    pub fn rebuild_from_index(&mut self, root: &Path, index: &Index) -> Result<()> {
        let library = Library::from_index(root, index.clone());
        self.rebuild_from_library(&library)
    }
}

/// Stream a file through SHA-256 without loading it into memory.
pub fn sha256_file(path: &Path) -> Result<String> {
    let file =
        File::open(path).with_context(|| format!("не удалось открыть {}", path.display()))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .with_context(|| format!("не удалось прочитать {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

/// Return the normalized audio extension if the document looks like music.
///
/// Telegram sends music both as `audio/*` and as generic documents, so the
/// filename extension is checked as well.
pub fn audio_extension(mime: &str, filename: &str) -> Option<String> {
    let clean_name = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    if let Some((_, ext)) = clean_name.rsplit_once('.') {
        let ext = ext.to_ascii_lowercase();
        if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
            return Some(ext);
        }
    }
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let ext = match mime.as_str() {
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg-3" => "mp3",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "wav",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/aac" | "audio/aacp" => "aac",
        _ => return None,
    };
    Some(ext.to_string())
}

/// True when a Telegram document should be treated as an audio track.
pub fn is_audio_document(mime: &str, filename: &str) -> bool {
    mime.trim().to_ascii_lowercase().starts_with("audio/")
        || audio_extension(mime, filename).is_some()
}

/// Make a filesystem-safe file stem from a track title or original filename.
pub fn sanitize_stem(input: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in input.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_sep = false;
        } else if !last_sep && !out.is_empty() {
            out.push('_');
            last_sep = true;
        }
    }
    let trimmed = out.trim_matches('_');
    let limited: String = trimmed.chars().take(64).collect();
    let limited = limited.trim_end_matches('_').to_string();
    if limited.is_empty() {
        "track".to_string()
    } else {
        limited
    }
}

/// Extract "Artist - Title" from a filename stem when tags are missing.
pub fn split_artist_title(stem: &str) -> (Option<String>, Option<String>) {
    let cleaned = stem.trim();
    if let Some((left, right)) = cleaned.split_once(" - ") {
        let artist = left.trim();
        let title = right.trim();
        if !artist.is_empty() && !title.is_empty() {
            return (Some(artist.to_string()), Some(title.to_string()));
        }
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use minispot_core::Track;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("minispot-dedup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn sha256_matches_known_vector_and_detects_changes() {
        let dir = temp_dir("hash");
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        std::fs::write(&a, b"abc").expect("write");
        std::fs::write(&b, b"abd").expect("write");
        assert_eq!(
            sha256_file(&a).expect("hash"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(
            sha256_file(&a).expect("hash"),
            sha256_file(&b).expect("hash")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_tracks_hashes_and_skipped_messages() {
        let dir = temp_dir("state");
        let path = dir.join(".sync_state.json");
        let mut state = SyncState::load(&path).expect("missing state");
        assert!(state.is_empty());
        state.record_hash("abc", "tg_1");
        state.skip_msg(10);
        assert!(state.knows_hash("abc"));
        assert!(state.is_skipped_msg(10));
        assert!(!state.is_skipped_msg(11));
        state.save(&path).expect("save");

        let mut loaded = SyncState::load(&path).expect("load");
        assert_eq!(loaded.tracked_hashes(), 1);
        assert!(loaded.knows_hash("abc"));
        assert!(loaded.is_skipped_msg(10));

        loaded.remove_track("tg_1");
        assert!(!loaded.knows_hash("abc"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_from_index_recovers_hashes() {
        let dir = temp_dir("rebuild");
        std::fs::create_dir_all(dir.join("audio")).expect("mkdir");
        std::fs::write(dir.join("audio/a.mp3"), b"first").expect("write");
        std::fs::write(dir.join("audio/b.mp3"), b"second").expect("write");
        let index = Index::new(vec![
            Track {
                id: "a".into(),
                title: "A".into(),
                artist: String::new(),
                album: None,
                duration: 0,
                path: "audio/a.mp3".into(),
                cover_path: None,
                added_at: 0,
                tg_msg_id: 1,
                source: None,
                source_url: None,
                content_hash: None,
                cached_path: None,
                stream_headers: None,
            },
            Track {
                id: "b".into(),
                title: "B".into(),
                artist: String::new(),
                album: None,
                duration: 0,
                path: "audio/b.mp3".into(),
                cover_path: None,
                added_at: 0,
                tg_msg_id: 2,
                source: None,
                source_url: None,
                content_hash: None,
                cached_path: None,
                stream_headers: None,
            },
            Track {
                id: "missing".into(),
                title: "Missing".into(),
                artist: String::new(),
                album: None,
                duration: 0,
                path: "audio/missing.mp3".into(),
                cover_path: None,
                added_at: 0,
                tg_msg_id: 3,
                source: None,
                source_url: None,
                content_hash: None,
                cached_path: None,
                stream_headers: None,
            },
        ]);
        let mut state = SyncState::default();
        state.rebuild_from_index(&dir, &index).expect("rebuild");
        assert_eq!(state.tracked_hashes(), 2);
        let hash_a = sha256_file(&dir.join("audio/a.mp3")).expect("hash");
        assert!(state.knows_hash(&hash_a));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_audio_by_mime_or_extension() {
        assert!(is_audio_document("audio/mpeg", "song.bin"));
        assert!(is_audio_document(
            "application/octet-stream",
            "Artist - Song.flac"
        ));
        assert!(is_audio_document("", "track.MP3"));
        assert!(!is_audio_document("video/mp4", "clip.mp4"));
        assert!(!is_audio_document("image/jpeg", "cover.jpg"));
        assert!(!is_audio_document("text/plain", "notes.txt"));

        assert_eq!(audio_extension("audio/mpeg", "x").as_deref(), Some("mp3"));
        assert_eq!(audio_extension("audio/flac", "x").as_deref(), Some("flac"));
        assert_eq!(audio_extension("audio/ogg", "x").as_deref(), Some("ogg"));
        assert_eq!(audio_extension("audio/wav", "x").as_deref(), Some("wav"));
        assert_eq!(audio_extension("audio/mp4", "x").as_deref(), Some("m4a"));
        assert_eq!(
            audio_extension("audio/mpeg", "track.FLAC").as_deref(),
            Some("flac")
        );
        assert_eq!(
            audio_extension("application/octet-stream", "track.opus").as_deref(),
            Some("opus")
        );
        assert_eq!(audio_extension("audio/unknown", "x.bin"), None);
    }

    #[test]
    fn sanitizes_stems_and_splits_artist_title() {
        assert_eq!(
            sanitize_stem("Aphex Twin - Windowlicker"),
            "aphex_twin_windowlicker"
        );
        assert_eq!(
            sanitize_stem("  Кино — Группа крови  "),
            "кино_группа_крови"
        );
        assert_eq!(sanitize_stem("../../etc/passwd"), "etc_passwd");
        assert_eq!(sanitize_stem("!!!"), "track");
        assert_eq!(sanitize_stem(""), "track");
        let long = "a".repeat(200);
        assert!(sanitize_stem(&long).len() <= 64);

        assert_eq!(
            split_artist_title("Aphex Twin - Windowlicker"),
            (Some("Aphex Twin".into()), Some("Windowlicker".into()))
        );
        assert_eq!(split_artist_title("NoSeparator"), (None, None));
        assert_eq!(split_artist_title(" - broken"), (None, None));
    }
}
