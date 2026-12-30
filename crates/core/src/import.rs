//! Library transfer formats: `import_manifest.json` and Exportify CSV.
//!
//! A manifest is a plain JSON array:
//! `[{"source": "...", "title": "...", "artist": "...", "album": "...",
//!    "duration": 123, "playlist": "..."}]`.
//! All fields except `title` are optional when reading.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::storage;
use crate::CoreError;

/// One track to import from another music service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ManifestEntry {
    /// Original source identifier or URL (Spotify URI, Yandex link, etc.).
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Duration in whole seconds (0 when unknown).
    pub duration: u32,
    /// Target playlist name, if the track belongs to one.
    pub playlist: Option<String>,
}

impl ManifestEntry {
    /// Query used to match the track on YouTube via yt-dlp.
    pub fn match_query(&self) -> String {
        let artist = self.artist.trim();
        let title = self.title.trim();
        match (artist.is_empty(), title.is_empty()) {
            (false, false) => format!("{artist} - {title}"),
            (true, false) => title.to_string(),
            (false, true) => artist.to_string(),
            (true, true) => String::new(),
        }
    }

    /// Normalised playlist name, if any.
    pub fn playlist_name(&self) -> Option<&str> {
        self.playlist
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }

    pub fn is_valid(&self) -> bool {
        !self.title.trim().is_empty() || !self.artist.trim().is_empty()
    }
}

/// Contents of `import_manifest.json`.
pub type Manifest = Vec<ManifestEntry>;

pub fn load_manifest(path: &Path) -> Result<Manifest, CoreError> {
    storage::read_json(path)
}

pub fn save_manifest(path: &Path, manifest: &Manifest) -> Result<(), CoreError> {
    storage::write_json_atomic(path, manifest)
}

/// Split one CSV line into fields, honouring double quotes and `""` escapes.
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    fields.push(current);
    fields
}

fn normalize_header(header: &str) -> String {
    header
        .trim()
        .trim_start_matches('\u{feff}')
        .to_lowercase()
        .replace([' ', '_', '-'], "")
}

fn find_column(headers: &[String], candidates: &[&str]) -> Option<usize> {
    headers.iter().position(|header| {
        let norm = normalize_header(header);
        candidates
            .iter()
            .any(|candidate| norm == normalize_header(candidate))
    })
}

fn parse_duration(value: &str, header: &str) -> u32 {
    let trimmed = value.trim().replace(',', ".");
    let Ok(number) = trimmed.parse::<f64>() else {
        return 0;
    };
    if !number.is_finite() || number < 0.0 {
        return 0;
    }
    let header = normalize_header(header);
    if header.contains("ms") || header.contains("миллисек") || number > 10_000.0 {
        (number / 1000.0).round() as u32
    } else {
        number.round() as u32
    }
}

/// Parse a CSV exported by Exportify (or a simple `title,artist,album,duration`
/// file). `playlist` is attached to every entry when non-empty.
pub fn parse_csv_manifest(
    text: &str,
    default_playlist: Option<&str>,
    source_name: &str,
) -> Vec<ManifestEntry> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Vec::new();
    };
    let headers = split_csv_line(header_line);
    let title_idx = find_column(&headers, &["Track Name", "title", "name", "название"]);
    let artist_idx = find_column(
        &headers,
        &[
            "Artist Name(s)",
            "Artist Name",
            "Artist",
            "artists",
            "исполнитель",
        ],
    );
    let album_idx = find_column(&headers, &["Album Name", "album", "альбом"]);
    let duration_idx = find_column(
        &headers,
        &[
            "Track Duration (ms)",
            "Track Duration",
            "duration",
            "duration_ms",
            "длительность",
        ],
    );
    let uri_idx = find_column(&headers, &["Track URI", "spotify:track", "source", "url"]);
    let playlist_idx = find_column(&headers, &["playlist", "плейлист"]);

    let playlist = default_playlist
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string);

    let mut entries = Vec::new();
    for line in lines {
        let fields = split_csv_line(line);
        let get = |idx: Option<usize>| -> String {
            idx.and_then(|i| fields.get(i))
                .map(|value| value.trim().to_string())
                .unwrap_or_default()
        };
        let title = title_idx.map(|i| get(Some(i))).unwrap_or_default();
        let artist = artist_idx.map(|i| get(Some(i))).unwrap_or_default();
        if title.is_empty() && artist.is_empty() {
            continue;
        }
        let duration = duration_idx
            .and_then(|i| fields.get(i).zip(headers.get(i)))
            .map(|(value, header)| parse_duration(value, header))
            .unwrap_or(0);
        let album = album_idx
            .and_then(|i| fields.get(i))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let uri = uri_idx
            .and_then(|i| fields.get(i))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| source_name.to_string());
        let row_playlist = playlist_idx
            .and_then(|i| fields.get(i))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| playlist.clone());
        entries.push(ManifestEntry {
            source: uri,
            title,
            artist,
            album,
            duration,
            playlist: row_playlist,
        });
    }
    entries
}

/// Read an Exportify/CSV file from disk.
pub fn load_csv_manifest(
    path: &Path,
    default_playlist: Option<&str>,
    source_name: &str,
) -> Result<Manifest, CoreError> {
    let raw = std::fs::read_to_string(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(parse_csv_manifest(&raw, default_playlist, source_name))
}

/// Read a manifest or CSV file based on its extension.
pub fn load_any_manifest(
    path: &Path,
    default_playlist: Option<&str>,
) -> Result<Manifest, CoreError> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "csv" {
        load_csv_manifest(path, default_playlist, "csv")
    } else {
        load_manifest(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_roundtrips_and_builds_match_query() {
        let manifest = vec![ManifestEntry {
            source: "spotify:track:1".into(),
            title: "Sudno".into(),
            artist: "Molchat Doma".into(),
            album: Some("Etazhi".into()),
            duration: 200,
            playlist: Some("Любимое".into()),
        }];
        let json = serde_json::to_string(&manifest).expect("serialize");
        let decoded: Manifest = serde_json::from_str(&json).expect("parse");
        assert_eq!(decoded, manifest);
        assert_eq!(decoded[0].match_query(), "Molchat Doma - Sudno");
        assert_eq!(decoded[0].playlist_name(), Some("Любимое"));
        assert!(decoded[0].is_valid());

        let partial: Manifest =
            serde_json::from_str(r#"[{"title":"Only title"}]"#).expect("partial");
        assert_eq!(partial[0].title, "Only title");
        assert_eq!(partial[0].duration, 0);
        assert_eq!(partial[0].match_query(), "Only title");
        assert_eq!(partial[0].playlist_name(), None);
    }

    #[test]
    fn parses_exportify_csv_with_quotes_and_ms_duration() {
        let csv = "Track URI,Track Name,Artist Name(s),Album Name,Track Duration (ms),Added At\n\
                   spotify:track:1,\"Hello, World\",\"A, B\",Album,245000,2024-01-01\n\
                   spotify:track:2,\"Quote \"\"X\"\"\",Solo,,180000,2024-01-02\n";
        let manifest = parse_csv_manifest(csv, Some("  Мой плейлист "), "spotify");
        assert_eq!(manifest.len(), 2);
        assert_eq!(manifest[0].title, "Hello, World");
        assert_eq!(manifest[0].artist, "A, B");
        assert_eq!(manifest[0].album.as_deref(), Some("Album"));
        assert_eq!(manifest[0].duration, 245);
        assert_eq!(manifest[0].playlist.as_deref(), Some("Мой плейлист"));
        assert_eq!(manifest[0].source, "spotify:track:1");
        assert_eq!(manifest[1].title, "Quote \"X\"");
        assert_eq!(manifest[1].album, None);
        assert_eq!(manifest[1].duration, 180);
    }

    #[test]
    fn parses_simple_csv_and_ignores_blank_lines() {
        let csv = "title,artist,album,duration\n\nSong,Artist,Record,225\nSecond,Other,,120\n";
        let manifest = parse_csv_manifest(csv, None, "csv");
        assert_eq!(manifest.len(), 2);
        assert_eq!(manifest[0].duration, 225);
        assert_eq!(manifest[1].duration, 120);
        assert_eq!(manifest[1].playlist, None);
    }
}
