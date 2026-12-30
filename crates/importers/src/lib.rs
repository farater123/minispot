//! Track importers: resolve links and download audio via `yt-dlp`.
//!
//! Supported sources: YouTube / YouTube Music, SoundCloud, VK, Яндекс.Музыка
//! and any other site known to yt-dlp; Spotify playlists/albums/tracks are
//! resolved through the Web API (or an Exportify CSV) and matched to YouTube
//! audio with an explicit "это match" marker.
//!
//! `download(track, dest)` treats `dest` as a file stem: yt-dlp appends the
//! real extension and the actual path is returned.

#![forbid(unsafe_code)]

pub mod library;
pub mod metadata;
pub mod spotify;
pub mod ytdlp;

use std::path::Path;

use anyhow::Result;
use minispot_core::{AudioQuality, ImportConfig};
use serde::{Deserialize, Serialize};

pub use library::{download_entry_to_library, download_to_library, rebuild_index, ImportedTrack};
pub use metadata::{extract_tags, sha256_file, track_id_for, CoverArt, TagInfo};
pub use spotify::SpotifyImporter;
pub use ytdlp::{StreamInfo, YtDlp};

/// One resolved track or a collection (playlist/album) of tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ResolvedTrack {
    /// Source id: `youtube`, `youtube_music`, `soundcloud`, `vk`, `yandex`,
    /// `spotify`, `csv`, etc.
    pub source: String,
    /// Canonical source URL (used for deduplication and shown in the UI).
    pub source_url: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Duration in whole seconds (0 = unknown).
    pub duration: u32,
    pub thumbnail_url: Option<String>,
    /// When set, audio is searched on YouTube with this query (Spotify match).
    pub match_query: Option<String>,
    /// Non-empty when this is a playlist/album.
    pub entries: Vec<ResolvedTrack>,
}

impl ResolvedTrack {
    pub fn is_collection(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn leaf_count(&self) -> usize {
        if self.is_collection() {
            self.entries.len()
        } else {
            1
        }
    }

    /// True when audio is obtained by matching on YouTube rather than from
    /// the original service (Spotify).
    pub fn is_match(&self) -> bool {
        self.match_query.is_some() || self.source == "spotify"
    }

    pub fn display_artist(&self) -> &str {
        let trimmed = self.artist.trim();
        if trimmed.is_empty() {
            "Неизвестный исполнитель"
        } else {
            trimmed
        }
    }

    /// Query used to find audio on YouTube.
    pub fn search_query(&self) -> String {
        if let Some(query) = self.match_query.as_deref() {
            if !query.trim().is_empty() {
                return query.trim().to_string();
            }
        }
        let artist = self.artist.trim();
        let title = self.title.trim();
        match (artist.is_empty(), title.is_empty()) {
            (false, false) => format!("{artist} - {title}"),
            (true, false) => title.to_string(),
            (false, true) => artist.to_string(),
            (true, true) => self.source_url.clone(),
        }
    }
}

/// Runtime settings of the importers, derived from `[import]`.
#[derive(Debug, Clone)]
pub struct ImporterConfig {
    pub yt_dlp: String,
    pub ffmpeg: String,
    pub quality: AudioQuality,
    pub spotify_client_id: Option<String>,
    pub spotify_client_secret: Option<String>,
}

impl Default for ImporterConfig {
    fn default() -> Self {
        Self::from_import_config(&ImportConfig::default())
    }
}

impl ImporterConfig {
    pub fn from_import_config(config: &ImportConfig) -> Self {
        let (spotify_client_id, spotify_client_secret) = match config.spotify_credentials() {
            Some((id, secret)) => (Some(id), Some(secret)),
            None => (None, None),
        };
        Self {
            yt_dlp: config.yt_dlp_path(),
            ffmpeg: config.ffmpeg_path(),
            quality: config.quality,
            spotify_client_id,
            spotify_client_secret,
        }
    }
}

/// Common interface for every source importer.
pub trait TrackImporter {
    /// Human-readable importer name.
    fn name(&self) -> &'static str;
    /// Whether this importer can resolve `url`.
    fn supports(&self, url: &str) -> bool;
    /// Resolve a URL into a single track or a playlist/album collection.
    fn resolve(&self, url: &str) -> Result<ResolvedTrack>;
    /// Download a resolved track into `dest` (file stem) and return the real
    /// file path.
    fn download(&self, track: &ResolvedTrack, dest: &Path) -> Result<std::path::PathBuf>;

    /// Same as [`TrackImporter::download`] with per-track progress (0..=100).
    fn download_with_progress(
        &self,
        track: &ResolvedTrack,
        dest: &Path,
        progress: &mut dyn FnMut(u8),
    ) -> Result<std::path::PathBuf> {
        let _ = progress;
        self.download(track, dest)
    }
}

/// Domains handled by yt-dlp in this build.
const YTDLP_HOSTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "music.youtube.com",
    "soundcloud.com",
    "soundcloud.app.goo.gl",
    "vk.com",
    "vkvideo.ru",
    "music.vk.com",
    "yandex.ru",
    "yandex.com",
    "music.yandex.ru",
    "music.yandex.com",
    "music.yandex.by",
    "music.yandex.kz",
    "bandcamp.com",
];

fn host_matches(url: &str, host: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let without_scheme = lower
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&lower);
    let host_part = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split('@')
        .next_back()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    host_part == host || host_part.ends_with(&format!(".{host}"))
}

/// True if `url` is a Spotify link or URI.
pub fn is_spotify(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("spotify:") || host_matches(trimmed, "spotify.com")
}

/// True if the URL looks like a supported link (Spotify or yt-dlp site).
pub fn supports_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_spotify(trimmed) {
        return true;
    }
    YTDLP_HOSTS.iter().any(|host| host_matches(trimmed, host))
        || (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
}

/// Resolve any supported URL.
pub fn resolve_url(url: &str, config: &ImporterConfig) -> Result<ResolvedTrack> {
    let url = url.trim();
    if url.is_empty() {
        anyhow::bail!("Ссылка пустая");
    }
    if is_spotify(url) {
        let importer = SpotifyImporter::new(config)?;
        importer.resolve(url)
    } else if supports_url(url) {
        let yt = YtDlp::new(config);
        yt.resolve(url)
    } else {
        anyhow::bail!(
            "Неподдерживаемая ссылка. Поддерживаются YouTube / YouTube Music, SoundCloud, VK, \
             Яндекс.Музыка, Spotify и другие сайты, известные yt-dlp."
        )
    }
}

/// Download a resolved track (directly via yt-dlp or YouTube match for
/// Spotify) into `dest` (file stem).
pub fn download_resolved(
    track: &ResolvedTrack,
    dest: &Path,
    config: &ImporterConfig,
    progress: &mut dyn FnMut(u8),
) -> Result<std::path::PathBuf> {
    if track.source == "spotify" || track.match_query.is_some() {
        let yt = YtDlp::new(config);
        let query = track.search_query();
        if query.is_empty() {
            anyhow::bail!("Нечего искать на YouTube для «{}»", track.title);
        }
        return yt.search_and_download(&query, dest, progress);
    }
    let yt = YtDlp::new(config);
    yt.download_with_progress(track, dest, progress)
}

/// Search YouTube and return up to `limit` candidates (used by AI search).
pub fn search_youtube(
    query: &str,
    limit: usize,
    config: &ImporterConfig,
) -> Result<Vec<ResolvedTrack>> {
    let yt = YtDlp::new(config);
    yt.search(query, limit.clamp(1, 10))
}

/// YouTube search returning `(track, view_count)` pairs for ranking online
/// recommendations.
pub fn search_youtube_detailed(
    query: &str,
    limit: usize,
    config: &ImporterConfig,
) -> Result<Vec<(ResolvedTrack, Option<u64>)>> {
    let yt = YtDlp::new(config);
    yt.search_detailed(query, limit.clamp(1, 10))
}

/// Check that yt-dlp is runnable and return its version string.
pub fn yt_dlp_version(config: &ImporterConfig) -> Result<String, String> {
    YtDlp::new(config).check_available()
}

/// Update yt-dlp (`yt-dlp -U`) and return a short summary.
pub fn update_yt_dlp(config: &ImporterConfig) -> Result<String, String> {
    YtDlp::new(config)
        .update()
        .map_err(|err| format!("{err:#}"))
}

/// Resolve a direct audio stream URL for online playback.
pub fn stream_url(input: &str, config: &ImporterConfig) -> Result<StreamInfo> {
    YtDlp::new(config).stream_url(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_hosts() {
        assert!(supports_url("https://www.youtube.com/watch?v=abc"));
        assert!(supports_url("https://youtu.be/abc"));
        assert!(supports_url("https://music.youtube.com/playlist?list=x"));
        assert!(supports_url("https://soundcloud.com/user/sets/mix"));
        assert!(supports_url("https://vk.com/music/playlist/1_2"));
        assert!(supports_url("https://music.yandex.ru/album/1/track/2"));
        assert!(supports_url("https://open.spotify.com/playlist/abc"));
        assert!(is_spotify("spotify:track:abc"));
        assert!(is_spotify("https://open.spotify.com/intl-ru/track/abc"));
        assert!(!supports_url(""));
        assert!(!supports_url("not a url"));
        assert!(!is_spotify("https://youtu.be/abc"));
    }

    #[test]
    fn resolved_track_helpers() {
        let track = ResolvedTrack {
            source: "spotify".into(),
            source_url: "https://open.spotify.com/track/1".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            duration: 100,
            thumbnail_url: None,
            match_query: Some("Artist - Song".into()),
            entries: Vec::new(),
        };
        assert!(!track.is_collection());
        assert_eq!(track.leaf_count(), 1);
        assert!(track.is_match());
        assert_eq!(track.search_query(), "Artist - Song");

        let playlist = ResolvedTrack {
            title: "Mix".into(),
            entries: vec![track.clone()],
            ..ResolvedTrack::default()
        };
        assert!(playlist.is_collection());
        assert_eq!(playlist.leaf_count(), 1);
    }
}
