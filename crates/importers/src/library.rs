//! Downloading resolved tracks into the minispot library directory.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use minispot_core::{unix_now, Index, ManifestEntry, Track};

use crate::metadata::{extract_tags, sha256_file, track_id_for};
use crate::{download_resolved, ImporterConfig, ResolvedTrack};

const AUDIO_EXTS: &[&str] = &[
    "mp3", "m4a", "webm", "opus", "ogg", "oga", "flac", "wav", "aac", "mp4",
];

/// Result of downloading one track into the library.
#[derive(Debug, Clone)]
pub struct ImportedTrack {
    /// Track ready to be inserted into `index.json`.
    pub track: Track,
    /// Absolute path of the downloaded audio file.
    pub audio_path: PathBuf,
    /// True when the audio was matched on YouTube (Spotify imports).
    pub is_match: bool,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn save_cover_from_bytes(
    library_dir: &Path,
    id: &str,
    bytes: &[u8],
    extension: &str,
) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let covers = library_dir.join("covers");
    if std::fs::create_dir_all(&covers).is_err() {
        return None;
    }
    let rel = format!("covers/{id}.{extension}");
    std::fs::write(library_dir.join(&rel), bytes).ok()?;
    Some(rel)
}

fn download_thumbnail(url: &str) -> Option<(Vec<u8>, &'static str)> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    let client = minispot_core::http::blocking_client(Duration::from_secs(15)).ok()?;
    let response = client.get(url).send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().ok()?.to_vec();
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let extension = if bytes.starts_with(&[0xFF, 0xD8]) {
        "jpg"
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else {
        return None;
    };
    Some((bytes, extension))
}

fn finalize_download(
    resolved: &ResolvedTrack,
    library_dir: &Path,
    id: &str,
    actual: PathBuf,
) -> Result<ImportedTrack> {
    let audio_dir = library_dir.join("audio");
    std::fs::create_dir_all(&audio_dir)
        .with_context(|| format!("не удалось создать {}", audio_dir.display()))?;

    // Normalise the file name to `<id>.<ext>` if yt-dlp produced something else.
    // yt-dlp prints an absolute path while `desired` may be relative: both can
    // point to the very same file, and deleting `desired` first would delete
    // the freshly downloaded audio. Compare canonical paths before moving.
    let mut audio_path = actual;
    if !audio_path.is_file() {
        anyhow::bail!("скачанный файл не найден: {}", audio_path.display());
    }
    let ext = audio_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("m4a")
        .to_ascii_lowercase();
    let desired = audio_dir.join(format!("{id}.{ext}"));
    if audio_path != desired {
        let same_file = match (
            std::fs::canonicalize(&audio_path),
            std::fs::canonicalize(&desired),
        ) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if same_file {
            audio_path = desired;
        } else {
            if desired.exists() {
                let _ = std::fs::remove_file(&desired);
            }
            if std::fs::rename(&audio_path, &desired).is_ok() {
                audio_path = desired;
            }
        }
    }
    let file_name = audio_path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{id}.{ext}"));
    let rel_path = format!("audio/{file_name}");

    let tags = extract_tags(&audio_path).unwrap_or_default();
    let title = non_empty(tags.title)
        .or_else(|| non_empty(Some(resolved.title.clone())))
        .unwrap_or_else(|| "Без названия".to_string());
    let artist = non_empty(tags.artist)
        .or_else(|| non_empty(Some(resolved.artist.clone())))
        .unwrap_or_else(|| "Неизвестный исполнитель".to_string());
    let album = non_empty(tags.album).or_else(|| non_empty(resolved.album.clone()));
    let duration = if tags.duration_secs > 0 {
        tags.duration_secs
    } else {
        resolved.duration
    };

    let cover_path = match tags.cover {
        Some(cover) => save_cover_from_bytes(library_dir, id, &cover.bytes, cover.extension),
        None => resolved
            .thumbnail_url
            .as_deref()
            .and_then(download_thumbnail)
            .and_then(|(bytes, extension)| {
                save_cover_from_bytes(library_dir, id, &bytes, extension)
            }),
    };

    let content_hash = sha256_file(&audio_path).ok();
    let track = Track {
        id: id.to_string(),
        title,
        artist,
        album,
        duration,
        path: rel_path,
        cover_path,
        added_at: unix_now(),
        tg_msg_id: 0,
        source: non_empty(Some(resolved.source.clone())),
        source_url: non_empty(Some(resolved.source_url.clone())),
        content_hash,
        cached_path: None,
        stream_headers: None,
    };
    Ok(ImportedTrack {
        track,
        audio_path,
        is_match: resolved.is_match(),
    })
}

/// Download a resolved track into `library_dir` under the given `id`.
pub fn download_to_library(
    config: &ImporterConfig,
    resolved: &ResolvedTrack,
    library_dir: &Path,
    id: &str,
    progress: &mut dyn FnMut(u8),
) -> Result<ImportedTrack> {
    let audio_dir = library_dir.join("audio");
    std::fs::create_dir_all(&audio_dir)
        .with_context(|| format!("не удалось создать {}", audio_dir.display()))?;
    let stem = audio_dir.join(id);
    let actual = download_resolved(resolved, &stem, config, progress)?;
    finalize_download(resolved, library_dir, id, actual)
}

/// Convert a manifest entry into a resolved track (matched on YouTube).
pub fn resolved_from_entry(entry: &ManifestEntry) -> ResolvedTrack {
    let source = entry.source.trim();
    let is_url = source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("spotify:")
        || source.starts_with("yandex:");
    let source_url = if is_url {
        source.to_string()
    } else {
        format!(
            "import:{}:{} - {}",
            if source.is_empty() {
                "manifest"
            } else {
                source
            },
            entry.artist.trim(),
            entry.title.trim()
        )
    };
    let match_query = {
        let query = entry.match_query();
        (!query.is_empty()).then_some(query)
    };
    ResolvedTrack {
        source: if source.contains("spotify") {
            "spotify".to_string()
        } else if source.is_empty() || source.starts_with("http") {
            "import".to_string()
        } else {
            source.to_string()
        },
        source_url,
        title: entry.title.clone(),
        artist: entry.artist.clone(),
        album: entry.album.clone(),
        duration: entry.duration,
        thumbnail_url: None,
        match_query,
        entries: Vec::new(),
    }
}

/// Deterministic track id for a manifest entry.
pub fn id_for_entry(entry: &ManifestEntry) -> String {
    let resolved = resolved_from_entry(entry);
    track_id_for(&format!("{}|{}", resolved.source_url, resolved.title))
}

/// Download a manifest entry into the library (YouTube match via yt-dlp).
pub fn download_entry_to_library(
    config: &ImporterConfig,
    entry: &ManifestEntry,
    library_dir: &Path,
    id: &str,
    progress: &mut dyn FnMut(u8),
) -> Result<ImportedTrack> {
    let resolved = resolved_from_entry(entry);
    download_to_library(config, &resolved, library_dir, id, progress)
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| AUDIO_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Rebuild `library/index.json` from the audio files on disk.
///
/// Existing entries are preserved (source URL, Telegram id, title) and updated
/// with fresh tag data, duration and content hash. Unknown files become new
/// tracks with ids derived from their file stem.
pub fn rebuild_index(library_dir: &Path) -> Result<Index> {
    let audio_dir = library_dir.join("audio");
    let existing = Index::load(&library_dir.join("index.json")).unwrap_or_default();
    let mut tracks: Vec<Track> = Vec::new();

    if audio_dir.exists() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&audio_dir)
            .with_context(|| format!("не удалось прочитать {}", audio_dir.display()))?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && is_audio_file(path))
            .collect();
        files.sort();
        for path in files {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            let stem = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("track")
                .to_string();
            let rel_path = format!("audio/{file_name}");
            let previous = existing
                .tracks()
                .iter()
                .find(|t| t.path == rel_path || t.id == stem)
                .cloned();
            let tags = extract_tags(&path).unwrap_or_default();
            let id = previous
                .as_ref()
                .map(|t| t.id.clone())
                .unwrap_or_else(|| stem.clone());

            let title = non_empty(tags.title)
                .or_else(|| {
                    previous
                        .as_ref()
                        .and_then(|t| non_empty(Some(t.title.clone())))
                })
                .unwrap_or_else(|| stem.clone());
            let artist = non_empty(tags.artist)
                .or_else(|| {
                    previous
                        .as_ref()
                        .and_then(|t| non_empty(Some(t.artist.clone())))
                })
                .unwrap_or_else(|| "Неизвестный исполнитель".to_string());
            let album =
                non_empty(tags.album).or_else(|| previous.as_ref().and_then(|t| t.album.clone()));
            let duration = if tags.duration_secs > 0 {
                tags.duration_secs
            } else {
                previous.as_ref().map(|t| t.duration).unwrap_or(0)
            };
            let cover_path = match previous.as_ref().and_then(|t| t.cover_path.clone()) {
                Some(rel) if library_dir.join(&rel).exists() => Some(rel),
                _ => {
                    let mut found = None;
                    for ext in ["jpg", "jpeg", "png"] {
                        let rel = format!("covers/{id}.{ext}");
                        if library_dir.join(&rel).exists() {
                            found = Some(rel);
                            break;
                        }
                    }
                    found
                }
            };
            let added_at = previous
                .as_ref()
                .map(|t| t.added_at)
                .filter(|ts| *ts > 0)
                .unwrap_or_else(|| {
                    std::fs::metadata(&path)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0)
                });
            tracks.push(Track {
                id,
                title,
                artist,
                album,
                duration,
                path: rel_path,
                cover_path,
                added_at,
                tg_msg_id: previous.as_ref().map(|t| t.tg_msg_id).unwrap_or(0),
                source: previous.as_ref().and_then(|t| t.source.clone()),
                source_url: previous.as_ref().and_then(|t| t.source_url.clone()),
                content_hash: sha256_file(&path).ok(),
                cached_path: None,
                stream_headers: None,
            });
        }
    }
    tracks.sort_by(|a, b| a.added_at.cmp(&b.added_at).then_with(|| a.id.cmp(&b.id)));
    let index = Index::new(tracks);
    index
        .save(&library_dir.join("index.json"))
        .map_err(|err| anyhow::anyhow!("не удалось сохранить index.json: {err}"))?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_bytes() -> Vec<u8> {
        let samples: u32 = 800;
        let data_len = samples * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&16000u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(44 + data_len as usize, 0);
        out
    }

    #[test]
    fn manifest_entry_resolution_and_ids() {
        let entry = ManifestEntry {
            source: "spotify:track:1".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: Some("Album".into()),
            duration: 100,
            playlist: Some("Mix".into()),
        };
        let resolved = resolved_from_entry(&entry);
        assert_eq!(resolved.source, "spotify");
        assert_eq!(resolved.source_url, "spotify:track:1");
        assert_eq!(resolved.match_query.as_deref(), Some("Artist - Song"));
        assert!(resolved.is_match());
        let id1 = id_for_entry(&entry);
        let id2 = id_for_entry(&entry);
        assert_eq!(id1, id2);
        assert!(id1.starts_with("imp_"));

        let generic = ManifestEntry {
            source: "yandex".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            ..ManifestEntry::default()
        };
        let resolved = resolved_from_entry(&generic);
        assert_eq!(resolved.source_url, "import:yandex:Artist - Song");
    }

    #[test]
    fn rebuild_index_scans_audio_and_preserves_existing_fields() {
        let dir = std::env::temp_dir().join(format!("minispot-rebuild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let audio = dir.join("audio");
        std::fs::create_dir_all(&audio).expect("mkdir");
        std::fs::write(audio.join("a.wav"), wav_bytes()).expect("write a");
        std::fs::write(audio.join("b.wav"), wav_bytes()).expect("write b");
        std::fs::write(audio.join("notes.txt"), b"ignore").expect("write txt");
        std::fs::create_dir_all(dir.join("covers")).expect("covers");
        std::fs::write(dir.join("covers/a.jpg"), b"img").expect("cover");

        let mut existing = Index::default();
        existing.upsert(Track {
            id: "a".into(),
            title: "Old Title".into(),
            artist: "Old Artist".into(),
            album: None,
            duration: 0,
            path: "audio/a.wav".into(),
            cover_path: None,
            added_at: 123,
            tg_msg_id: 0,
            source: Some("youtube".into()),
            source_url: Some("https://youtu.be/a".into()),
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        });
        existing.save(&dir.join("index.json")).expect("save");
        // Note: `Index::upsert` without a file path field; write manually.
        let index = rebuild_index(&dir).expect("rebuild");
        assert_eq!(index.len(), 2);
        let a = index.find("a").expect("a");
        assert_eq!(a.source_url.as_deref(), Some("https://youtu.be/a"));
        assert_eq!(a.cover_path.as_deref(), Some("covers/a.jpg"));
        assert_eq!(a.added_at, 123);
        assert!(a.content_hash.is_some());
        let b = index.find("b").expect("b");
        assert_eq!(b.path, "audio/b.wav");
        assert_eq!(b.duration, 0);
        let saved = Index::load(&dir.join("index.json")).expect("load");
        assert_eq!(saved.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finalize_keeps_file_when_actual_is_absolute_and_library_relative() {
        let rel = PathBuf::from("target").join(format!(
            "minispot-finalize-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&rel);
        let audio = rel.join("audio");
        std::fs::create_dir_all(&audio).expect("mkdir");
        let file = audio.join("imp_test.m4a");
        std::fs::write(&file, b"not-really-m4a-but-a-file").expect("write");
        let actual = std::fs::canonicalize(&file).expect("canonicalize");
        let resolved = ResolvedTrack {
            source: "youtube".into(),
            source_url: "https://www.youtube.com/watch?v=test".into(),
            title: "Test".into(),
            artist: "Artist".into(),
            ..ResolvedTrack::default()
        };
        let imported = finalize_download(&resolved, &rel, "imp_test", actual).expect("finalize");
        assert!(
            imported.audio_path.is_file(),
            "downloaded file must survive"
        );
        assert_eq!(imported.track.path, "audio/imp_test.m4a");
        assert!(imported.track.content_hash.is_some());
        let _ = std::fs::remove_dir_all(&rel);
    }
}
