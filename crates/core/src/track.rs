use serde::{Deserialize, Serialize};

/// A single audio track from the local library.
///
/// `path` and `cover_path` are relative to the library root so the whole
/// library directory can be moved without breaking the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    /// Duration in whole seconds. Zero means "unknown".
    #[serde(default)]
    pub duration: u32,
    pub path: String,
    #[serde(default)]
    pub cover_path: Option<String>,
    /// Unix timestamp (seconds) when the track was added to the library.
    #[serde(default)]
    pub added_at: i64,
    /// Telegram message id this track was downloaded from.
    #[serde(default)]
    pub tg_msg_id: i64,
    /// Where the track came from: `telegram`, `youtube`, `spotify`, etc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Canonical URL of the source page (used for deduplication).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// SHA-256 of the audio file (used for deduplication).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    /// Relative path to the cached online stream file (`cache/streams/...`),
    /// when the track was streamed from the internet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_path: Option<String>,
    /// HTTP headers required to fetch the stream (e.g. Referer/User-Agent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_headers: Option<std::collections::BTreeMap<String, String>>,
}

impl Track {
    /// Title suitable for display; never empty.
    pub fn display_title(&self) -> &str {
        let trimmed = self.title.trim();
        if trimmed.is_empty() {
            "Без названия"
        } else {
            trimmed
        }
    }

    /// Artist suitable for display; never empty.
    pub fn display_artist(&self) -> &str {
        let trimmed = self.artist.trim();
        if trimmed.is_empty() {
            "Неизвестный исполнитель"
        } else {
            trimmed
        }
    }

    /// Album suitable for display, if known.
    pub fn display_album(&self) -> Option<&str> {
        self.album
            .as_deref()
            .map(str::trim)
            .filter(|album| !album.is_empty())
    }
}

/// Format seconds as `m:ss` or `h:mm:ss`.
pub fn format_duration(total_secs: u32) -> String {
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(0), "0:00");
        assert_eq!(format_duration(7), "0:07");
        assert_eq!(format_duration(187), "3:07");
        assert_eq!(format_duration(3600), "1:00:00");
        assert_eq!(format_duration(3725), "1:02:05");
    }

    #[test]
    fn display_fallbacks() {
        let track = Track {
            id: "t".into(),
            title: "  ".into(),
            artist: String::new(),
            album: Some("  ".into()),
            duration: 0,
            path: "audio/t.mp3".into(),
            cover_path: None,
            added_at: 0,
            tg_msg_id: 1,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        };
        assert_eq!(track.display_title(), "Без названия");
        assert_eq!(track.display_artist(), "Неизвестный исполнитель");
        assert_eq!(track.display_album(), None);
    }
}
