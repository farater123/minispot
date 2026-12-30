//! Spotify metadata importer.
//!
//! Audio is **never** downloaded from Spotify: only public metadata is read
//! through the Web API (client credentials flow) and the track is matched on
//! YouTube via yt-dlp. The resulting tracks are marked as a "match" so the UI
//! can warn the user.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde_json::Value;

use crate::ytdlp::YtDlp;
use crate::{ImporterConfig, ResolvedTrack, TrackImporter};

const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const API_BASE: &str = "https://api.spotify.com/v1";

/// Importer for `open.spotify.com` links and `spotify:` URIs.
#[derive(Debug, Clone)]
pub struct SpotifyImporter {
    client_id: Option<String>,
    client_secret: Option<String>,
    yt: YtDlp,
    client: reqwest::blocking::Client,
}

impl SpotifyImporter {
    pub fn new(config: &ImporterConfig) -> Result<Self> {
        let client = minispot_core::http::blocking_client(Duration::from_secs(30))
            .map_err(anyhow::Error::msg)?;
        Ok(Self {
            client_id: config.spotify_client_id.clone(),
            client_secret: config.spotify_client_secret.clone(),
            yt: YtDlp::new(config),
            client,
        })
    }

    fn token(&self) -> Result<String> {
        let (Some(id), Some(secret)) = (&self.client_id, &self.client_secret) else {
            bail!(
                "Для ссылок Spotify нужны spotify_client_id и spotify_client_secret в секции \
                 [import] файла config.toml (создайте приложение на \
                 https://developer.spotify.com/dashboard). Либо экспортируйте плейлист через \
                 Exportify в CSV и используйте вкладку «Импорт библиотеки» — она не требует ключей."
            );
        };
        let response = self
            .client
            .post(TOKEN_URL)
            .basic_auth(id, Some(secret))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body("grant_type=client_credentials")
            .send()
            .context("не удалось подключиться к accounts.spotify.com")?;
        let status = response.status();
        let body = response.text().unwrap_or_default();
        if !status.is_success() {
            bail!(
                "Spotify отклонил client_id/secret (HTTP {}): {}",
                status.as_u16(),
                body.chars().take(200).collect::<String>()
            );
        }
        let value: Value =
            serde_json::from_str(&body).context("некорректный ответ токена Spotify")?;
        value
            .get("access_token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| anyhow!("в ответе Spotify нет access_token"))
    }

    fn get_json(&self, token: &str, url: &str) -> Result<Value> {
        let response = self
            .client
            .get(url)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .send()
            .with_context(|| format!("не удалось запросить {url}"))?;
        let status = response.status();
        if status.as_u16() == 429 {
            bail!("Spotify ограничил частоту запросов (HTTP 429), попробуйте позже");
        }
        if !status.is_success() {
            let body = response.text().unwrap_or_default();
            bail!(
                "Spotify API вернул ошибку HTTP {}: {}",
                status.as_u16(),
                body.chars().take(200).collect::<String>()
            );
        }
        response
            .json::<Value>()
            .with_context(|| format!("некорректный JSON от Spotify ({url})"))
    }
}

/// Parse a Spotify link or URI into `(kind, id)` where kind is `track`,
/// `album` or `playlist`.
pub fn parse_spotify_url(url: &str) -> Result<(String, String)> {
    let trimmed = url.trim();
    if let Some(rest) = trimmed.strip_prefix("spotify:") {
        let mut parts = rest.split(':');
        let kind = parts.next().unwrap_or("").to_ascii_lowercase();
        let id = parts.next().unwrap_or("").trim().to_string();
        if matches!(kind.as_str(), "track" | "album" | "playlist") && !id.is_empty() {
            return Ok((kind, id));
        }
        bail!("Неподдерживаемая Spotify-ссылка: {url}");
    }
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    let path = without_scheme
        .split_once('/')
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for (index, segment) in segments.iter().enumerate() {
        let kind = segment.to_ascii_lowercase();
        if matches!(kind.as_str(), "track" | "album" | "playlist") {
            if let Some(id) = segments.get(index + 1) {
                if !id.is_empty() {
                    return Ok((kind, (*id).to_string()));
                }
            }
        }
    }
    bail!("Неподдерживаемая ссылка Spotify: {url}")
}

fn parse_track(item: &Value) -> Option<ResolvedTrack> {
    // Playlist items wrap the track in an object with a `track` field.
    let track = item.get("track").unwrap_or(item);
    if track.is_null() {
        return None;
    }
    let kind = track.get("type").and_then(Value::as_str).unwrap_or("track");
    if kind != "track" {
        return None;
    }
    let id = track.get("id").and_then(Value::as_str)?;
    let title = track
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Без названия")
        .trim()
        .to_string();
    let artist = track
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str))
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let album_obj = track.get("album");
    let album = album_obj
        .and_then(|album| album.get("name"))
        .and_then(Value::as_str)
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let duration = track
        .get("duration_ms")
        .and_then(Value::as_f64)
        .filter(|ms| ms.is_finite() && *ms > 0.0)
        .map(|ms| (ms / 1000.0).round() as u32)
        .unwrap_or(0);
    let thumbnail_url = album_obj
        .and_then(|album| album.get("images"))
        .and_then(Value::as_array)
        .and_then(|images| images.first())
        .and_then(|image| image.get("url"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let source_url = track
        .get("external_urls")
        .and_then(|urls| urls.get("spotify"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://open.spotify.com/track/{id}"));
    let match_query = {
        let query = match (artist.is_empty(), title.is_empty()) {
            (false, false) => format!("{artist} - {title}"),
            (true, false) => title.clone(),
            (false, true) => artist.clone(),
            (true, true) => String::new(),
        };
        (!query.is_empty()).then_some(query)
    };
    Some(ResolvedTrack {
        source: "spotify".to_string(),
        source_url,
        title,
        artist,
        album,
        duration,
        thumbnail_url,
        match_query,
        entries: Vec::new(),
    })
}

impl TrackImporter for SpotifyImporter {
    fn name(&self) -> &'static str {
        "spotify"
    }

    fn supports(&self, url: &str) -> bool {
        crate::is_spotify(url)
    }

    fn resolve(&self, url: &str) -> Result<ResolvedTrack> {
        let (kind, id) = parse_spotify_url(url)?;
        let token = self.token()?;
        match kind.as_str() {
            "track" => {
                let value = self.get_json(&token, &format!("{API_BASE}/tracks/{id}"))?;
                parse_track(&value).ok_or_else(|| anyhow!("Не удалось разобрать трек Spotify"))
            }
            "album" => {
                let album = self.get_json(&token, &format!("{API_BASE}/albums/{id}"))?;
                let title = album
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Альбом Spotify")
                    .to_string();
                let artist = album
                    .get("artists")
                    .and_then(Value::as_array)
                    .map(|artists| {
                        artists
                            .iter()
                            .filter_map(|a| a.get("name").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                let mut entries = Vec::new();
                let mut next = Some(format!("{API_BASE}/albums/{id}/tracks?limit=50"));
                while let Some(page_url) = next.take() {
                    let page = self.get_json(&token, &page_url)?;
                    if let Some(items) = page.get("items").and_then(Value::as_array) {
                        for item in items {
                            if let Some(track) = parse_track(item) {
                                entries.push(track);
                            }
                        }
                    }
                    next = page.get("next").and_then(Value::as_str).map(str::to_string);
                }
                Ok(ResolvedTrack {
                    source: "spotify".into(),
                    source_url: url.to_string(),
                    title,
                    artist,
                    album: None,
                    duration: 0,
                    thumbnail_url: None,
                    match_query: None,
                    entries,
                })
            }
            "playlist" => {
                let mut entries = Vec::new();
                // Fetch playlist metadata first (for name/cover).
                let meta = self.get_json(
                    &token,
                    &format!("{API_BASE}/playlists/{id}?fields=name,images,owner(display_name)"),
                )?;
                let mut title = meta
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_default();
                let thumbnail_url = meta
                    .get("images")
                    .and_then(Value::as_array)
                    .and_then(|images| images.first())
                    .and_then(|image| image.get("url"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let mut next = Some(format!("{API_BASE}/playlists/{id}/tracks?limit=100"));
                while let Some(page_url) = next.take() {
                    let page = self.get_json(&token, &page_url)?;
                    if let Some(items) = page.get("items").and_then(Value::as_array) {
                        for item in items {
                            if let Some(track) = parse_track(item) {
                                entries.push(track);
                            }
                        }
                    }
                    next = page.get("next").and_then(Value::as_str).map(str::to_string);
                }
                if title.is_empty() {
                    title = "Плейлист Spotify".to_string();
                }
                Ok(ResolvedTrack {
                    source: "spotify".into(),
                    source_url: url.to_string(),
                    title,
                    artist: String::new(),
                    album: None,
                    duration: 0,
                    thumbnail_url,
                    match_query: None,
                    entries,
                })
            }
            _ => bail!("Неподдерживаемый тип ссылки Spotify: {kind}"),
        }
    }

    fn download(&self, track: &ResolvedTrack, dest: &Path) -> Result<PathBuf> {
        let mut noop = |_p: u8| {};
        self.download_with_progress(track, dest, &mut noop)
    }

    fn download_with_progress(
        &self,
        track: &ResolvedTrack,
        dest: &Path,
        progress: &mut dyn FnMut(u8),
    ) -> Result<PathBuf> {
        let query = track.search_query();
        if query.is_empty() {
            bail!("Нечего искать на YouTube для «{}»", track.title);
        }
        self.yt.search_and_download(&query, dest, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_spotify_links_and_uris() {
        assert_eq!(
            parse_spotify_url("https://open.spotify.com/track/abc123?si=x").expect("track"),
            ("track".into(), "abc123".into())
        );
        assert_eq!(
            parse_spotify_url("https://open.spotify.com/intl-ru/playlist/PL42").expect("playlist"),
            ("playlist".into(), "PL42".into())
        );
        assert_eq!(
            parse_spotify_url("spotify:album:ALB").expect("uri"),
            ("album".into(), "ALB".into())
        );
        assert!(parse_spotify_url("https://open.spotify.com/artist/1").is_err());
        assert!(parse_spotify_url("https://youtu.be/x").is_err());
    }

    #[test]
    fn parses_track_json_and_marks_match() {
        let item = json!({
            "track": {
                "id": "t1",
                "type": "track",
                "name": "Sudno",
                "artists": [{"name": "Molchat Doma"}, {"name": "Guest"}],
                "album": {
                    "name": "Etazhi",
                    "images": [{"url": "https://img/1.jpg"}]
                },
                "duration_ms": 200400,
                "external_urls": {"spotify": "https://open.spotify.com/track/t1"}
            }
        });
        let track = parse_track(&item).expect("track");
        assert_eq!(track.title, "Sudno");
        assert_eq!(track.artist, "Molchat Doma, Guest");
        assert_eq!(track.album.as_deref(), Some("Etazhi"));
        assert_eq!(track.duration, 200);
        assert_eq!(track.source, "spotify");
        assert_eq!(
            track.match_query.as_deref(),
            Some("Molchat Doma, Guest - Sudno")
        );
        assert!(track.is_match());
        assert_eq!(track.thumbnail_url.as_deref(), Some("https://img/1.jpg"));
        assert!(parse_track(&json!(null)).is_none());
        assert!(parse_track(&json!({"type": "episode", "id": "e"})).is_none());
    }

    #[test]
    fn missing_credentials_has_helpful_error() {
        let importer = SpotifyImporter::new(&ImporterConfig::default()).expect("importer");
        assert!(importer.supports("https://open.spotify.com/track/x"));
        let err = importer
            .resolve("https://open.spotify.com/track/x")
            .expect_err("must fail");
        let message = format!("{err:#}");
        assert!(message.contains("spotify_client_id"), "{message}");
        assert!(message.contains("Exportify"), "{message}");
    }
}
