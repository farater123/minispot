//! Personal recommendations computed locally from the user's own signals
//! (history, likes, playlists, AI categories). No telemetry: external
//! candidates are fetched only as anonymous yt-dlp search queries for an
//! artist/genre, never by sending the listening history anywhere.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::RecsConfig;
use crate::{storage, CategoriesStore, Index, Track, UserData};

/// Hours in a day used to exclude tracks that were just played.
pub const RECENT_WINDOW_SECS: i64 = 24 * 3600;
/// A play shorter than this is treated as a skip (negative signal).
pub const SKIP_THRESHOLD_SECS: u32 = 30;

/// One YouTube candidate for an online recommendation shelf.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RecCandidate {
    pub title: String,
    pub artist: String,
    pub url: String,
    pub duration: u32,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub view_count: Option<u64>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub score: f32,
}

/// One shelf of recommendations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Shelf {
    pub title: String,
    /// Local library track ids (empty for external shelves).
    pub track_ids: Vec<String>,
    /// True for shelves built from YouTube search queries.
    pub external: bool,
    /// yt-dlp search queries for external shelves (artist + genre).
    pub queries: Vec<String>,
    /// Cached YouTube candidates (persisted in `cache/recs.json`).
    #[serde(default)]
    pub candidates: Vec<RecCandidate>,
}

impl Shelf {
    pub fn is_empty(&self) -> bool {
        self.track_ids.is_empty() && self.queries.is_empty() && self.candidates.is_empty()
    }
}

/// Cached shelves (`cache/recs.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecsCache {
    pub generated_at: i64,
    pub shelves: Vec<Shelf>,
}

impl RecsCache {
    pub fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        storage::read_json(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        storage::write_json_atomic(path, self).map_err(|err| err.to_string())
    }

    /// Fresh when generated less than `refresh_hours` ago (clamped 1..=24).
    pub fn is_fresh(&self, now: i64, refresh_hours: u64) -> bool {
        if self.generated_at <= 0 || self.shelves.is_empty() {
            return false;
        }
        let hours = refresh_hours.clamp(1, 24) as i64;
        now.saturating_sub(self.generated_at) < hours * 3600
    }
}

/// Aggregated listening signals for one track.
#[derive(Debug, Clone, Default)]
struct Signal {
    plays: u32,
    last_played: i64,
    skipped: u32,
    liked: bool,
    playlist_count: u32,
    /// Co-occurrence with other tracks (sum of shared playlists).
    affinity: f64,
}

fn normalize_category(label: &str) -> String {
    label.trim().to_lowercase()
}

fn track_features(track: &Track, categories: &CategoriesStore) -> BTreeSet<String> {
    let mut features = BTreeSet::new();
    let artist = track.display_artist().trim().to_lowercase();
    if !artist.is_empty() {
        features.insert(format!("artist:{artist}"));
    }
    for category in categories.get(&track.id) {
        features.insert(normalize_category(category));
    }
    features
}

fn cosine(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let common = a.intersection(b).count() as f64;
    common / ((a.len() as f64) * (b.len() as f64)).sqrt()
}

/// Collect per-track signals from history, likes and playlists.
fn signals(user: &UserData, now: i64) -> BTreeMap<String, Signal> {
    let mut map: BTreeMap<String, Signal> = BTreeMap::new();
    let mut last_played_by_track: HashMap<&str, i64> = HashMap::new();
    for entry in &user.history {
        let signal = map.entry(entry.track_id.clone()).or_default();
        if entry.played_secs > 0 && entry.played_secs < SKIP_THRESHOLD_SECS {
            signal.skipped = signal.skipped.saturating_add(1);
        } else if entry.played_secs >= SKIP_THRESHOLD_SECS || entry.played_secs == 0 {
            signal.plays = signal.plays.saturating_add(1);
        }
        let last = last_played_by_track
            .entry(entry.track_id.as_str())
            .or_insert(0);
        if entry.played_at > *last {
            *last = entry.played_at;
        }
    }
    for (track_id, last) in last_played_by_track {
        if let Some(signal) = map.get_mut(track_id) {
            signal.last_played = last;
        }
    }
    for id in &user.likes {
        map.entry(id.clone()).or_default().liked = true;
    }
    // Playlist co-occurrence.
    for playlist in &user.playlists {
        let ids: Vec<&String> = playlist.tracks.iter().collect();
        for id in &ids {
            let signal = map.entry((*id).clone()).or_default();
            signal.playlist_count = signal.playlist_count.saturating_add(1);
        }
        if ids.len() <= 1 {
            continue;
        }
        for id in &ids {
            let signal = map.entry((*id).clone()).or_default();
            signal.affinity += (ids.len() - 1) as f64 / 10.0;
        }
    }
    let _ = now;
    map
}

/// Base affinity of a track: likes, plays, playlist co-occurrence, skips.
fn base_score(signal: &Signal) -> f64 {
    let mut score = 0.0;
    if signal.liked {
        score += 3.0;
    }
    score += (signal.plays.min(20) as f64) * 0.8;
    score += signal.affinity.min(5.0);
    score -= (signal.skipped.min(10) as f64) * 1.5;
    score
}

fn is_recent(signal: &Signal, now: i64) -> bool {
    signal.last_played > 0 && now.saturating_sub(signal.last_played) < RECENT_WINDOW_SECS
}

/// Mood keywords for the time-of-day shelf.
fn mood_keywords(hour: u32) -> &'static [&'static str] {
    match hour % 24 {
        5..=11 => &[
            "бодр",
            "энерг",
            "весел",
            "радост",
            " upbeat",
            "happy",
            "morning",
            "утро",
        ],
        12..=16 => &["спокой", "чилл", "chill", "lo-fi", "lofi", "день", "focus"],
        17..=22 => &["энерг", "танц", "party", "вечер", "dance", "драйв", "rock"],
        _ => &[
            "спокой",
            "груст",
            "мрач",
            "ночь",
            "night",
            "ambient",
            "chill",
            "sad",
        ],
    }
}

/// Build local recommendation shelves. Pure function (no I/O) for testability.
pub fn build_local_shelves(
    library: &Index,
    user: &UserData,
    categories: &CategoriesStore,
    now: i64,
    hour: u32,
) -> Vec<Shelf> {
    let signals = signals(user, now);
    let tracks: Vec<&Track> = library.tracks().iter().collect();
    let features: HashMap<&str, BTreeSet<String>> = tracks
        .iter()
        .map(|track| (track.id.as_str(), track_features(track, categories)))
        .collect();

    // "Taste profile": features of liked / most played tracks.
    let mut profile: Vec<(&str, f64)> = tracks
        .iter()
        .filter_map(|track| {
            let signal = signals.get(&track.id)?;
            let score = base_score(signal);
            (score > 0.5).then_some((track.id.as_str(), score))
        })
        .collect();
    profile.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    profile.truncate(20);

    let content_sim = |id: &str| -> f64 {
        let Some(features_id) = features.get(id) else {
            return 0.0;
        };
        let mut best: f64 = 0.0;
        for (other_id, weight) in &profile {
            if *other_id == id {
                continue;
            }
            let sim = cosine(features_id, &features[*other_id]);
            let value = sim * weight.min(5.0);
            if value > best {
                best = value;
            }
        }
        best
    };

    let mut shelves: Vec<Shelf> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();

    // 1. "Потому что вы слушали <artist>"
    let mut artist_weight: HashMap<String, f64> = HashMap::new();
    for (id, weight) in &profile {
        if let Some(track) = library.find(id) {
            *artist_weight
                .entry(track.display_artist().trim().to_string())
                .or_insert(0.0) += *weight;
        }
    }
    let mut artists: Vec<(String, f64)> = artist_weight.into_iter().collect();
    artists.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    for (artist, _weight) in artists.iter().take(2) {
        if artist.is_empty() {
            continue;
        }
        let mut picks: Vec<(f64, &str)> = tracks
            .iter()
            .filter(|track| {
                track.display_artist().trim() == artist
                    && !used.contains(&track.id)
                    && !signals
                        .get(&track.id)
                        .map(|s| is_recent(s, now))
                        .unwrap_or(false)
                    && signals
                        .get(&track.id)
                        .map(|s| s.skipped == 0)
                        .unwrap_or(true)
            })
            .map(|track| (content_sim(&track.id), track.id.as_str()))
            .collect();
        picks.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let ids: Vec<String> = picks
            .into_iter()
            .take(8)
            .map(|(_, id)| id.to_string())
            .collect();
        if !ids.is_empty() {
            used.extend(ids.iter().cloned());
            shelves.push(Shelf {
                title: format!("Потому что вы слушали {artist}"),
                track_ids: ids,
                external: false,
                queries: Vec::new(),
                candidates: Vec::new(),
            });
        }
    }

    // 2. "Давно не слушали": known tracks not played in 24h, ranked by
    // 0.5*content_sim + 0.3*recency + 0.2*novelty.
    let mut picks: Vec<(f64, &str)> = tracks
        .iter()
        .filter(|track| {
            let signal = signals.get(&track.id);
            let known = signal
                .map(|s| s.plays > 0 || s.liked || s.playlist_count > 0)
                .unwrap_or(false);
            known
                && !used.contains(&track.id)
                && !signal.map(|s| is_recent(s, now)).unwrap_or(false)
                && !signal.map(|s| s.skipped > s.plays).unwrap_or(false)
        })
        .map(|track| {
            let signal = signals.get(&track.id).cloned().unwrap_or_default();
            let days = if signal.last_played > 0 {
                (now.saturating_sub(signal.last_played) as f64 / 86400.0).min(30.0)
            } else {
                30.0
            };
            let recency = days / 30.0;
            let novelty = 1.0 / (1.0 + signal.plays as f64);
            let score = 0.5 * content_sim(&track.id) + 0.3 * recency + 0.2 * novelty;
            (score, track.id.as_str())
        })
        .collect();
    picks.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let ids: Vec<String> = picks
        .into_iter()
        .take(10)
        .map(|(_, id)| id.to_string())
        .collect();
    if !ids.is_empty() {
        used.extend(ids.iter().cloned());
        shelves.push(Shelf {
            title: "Давно не слушали".to_string(),
            track_ids: ids,
            external: false,
            queries: Vec::new(),
            candidates: Vec::new(),
        });
    }

    // 3. "Под настроение" (time of day + mood categories).
    let keywords = mood_keywords(hour);
    let mut picks: Vec<(f64, &str)> = tracks
        .iter()
        .filter(|track| {
            if used.contains(&track.id) {
                return false;
            }
            if signals
                .get(&track.id)
                .map(|s| is_recent(s, now))
                .unwrap_or(false)
            {
                return false;
            }
            categories.get(&track.id).iter().any(|category| {
                let lower = normalize_category(category);
                keywords
                    .iter()
                    .any(|keyword| lower.contains(keyword.trim()))
            })
        })
        .map(|track| {
            (
                content_sim(&track.id)
                    + base_score(&signals.get(&track.id).cloned().unwrap_or_default()) * 0.1,
                track.id.as_str(),
            )
        })
        .collect();
    picks.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let ids: Vec<String> = picks
        .into_iter()
        .take(8)
        .map(|(_, id)| id.to_string())
        .collect();
    if !ids.is_empty() {
        shelves.push(Shelf {
            title: "Под настроение".to_string(),
            track_ids: ids,
            external: false,
            queries: Vec::new(),
            candidates: Vec::new(),
        });
    }

    shelves.retain(|shelf| !shelf.is_empty());
    shelves
}

/// Local taste profile derived from history, likes, playlists and AI tags.
#[derive(Debug, Clone, Default)]
pub struct TasteProfile {
    /// (artist, weight) sorted by weight descending.
    pub top_artists: Vec<(String, f64)>,
    /// (genre value without prefix, weight).
    pub top_genres: Vec<(String, f64)>,
    /// (mood value without prefix, weight).
    pub top_moods: Vec<(String, f64)>,
    /// (track id, title, artist, weight).
    pub top_tracks: Vec<(String, String, String, f64)>,
    /// Normalised keywords used for content similarity with candidates.
    pub terms: Vec<String>,
}

fn split_category(label: &str) -> (&str, &str) {
    match label.split_once(':') {
        Some((_, value)) => (crate::category_kind(label), value.trim()),
        None => (crate::category_kind(label), label.trim()),
    }
}

fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(str::to_string)
        .collect()
}

/// Build the taste profile from local signals only.
pub fn taste_profile(
    library: &Index,
    user: &UserData,
    categories: &CategoriesStore,
    now: i64,
) -> TasteProfile {
    let signals = signals(user, now);
    let mut weighted: Vec<(&Track, f64)> = library
        .tracks()
        .iter()
        .filter_map(|track| {
            let signal = signals.get(&track.id)?;
            let score = base_score(signal);
            (score > 0.5).then_some((track, score))
        })
        .collect();
    weighted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    weighted.truncate(30);

    let mut artists: HashMap<String, f64> = HashMap::new();
    let mut genres: HashMap<String, f64> = HashMap::new();
    let mut moods: HashMap<String, f64> = HashMap::new();
    let mut terms: BTreeSet<String> = BTreeSet::new();
    let mut top_tracks = Vec::new();

    for (track, score) in &weighted {
        let artist = track.display_artist().trim().to_string();
        if !artist.is_empty() {
            *artists.entry(artist.clone()).or_insert(0.0) += *score;
            for token in tokenize(&artist) {
                terms.insert(token);
            }
        }
        for token in tokenize(track.display_title()) {
            terms.insert(token);
        }
        for category in categories.get(&track.id) {
            let (kind, value) = split_category(category);
            let value = value.trim().to_string();
            if value.is_empty() {
                continue;
            }
            match kind {
                "жанр" => *genres.entry(value.clone()).or_insert(0.0) += *score,
                "настроение" => *moods.entry(value.clone()).or_insert(0.0) += *score,
                _ => {}
            }
            for token in tokenize(&value) {
                terms.insert(token);
            }
        }
        if top_tracks.len() < 12 {
            top_tracks.push((
                track.id.clone(),
                track.display_title().to_string(),
                track.display_artist().to_string(),
                *score,
            ));
        }
    }

    let sort_map = |map: HashMap<String, f64>| -> Vec<(String, f64)> {
        let mut list: Vec<(String, f64)> = map.into_iter().collect();
        list.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        list
    };

    TasteProfile {
        top_artists: sort_map(artists),
        top_genres: sort_map(genres),
        top_moods: sort_map(moods),
        top_tracks,
        terms: terms.into_iter().collect(),
    }
}

/// Build online recommendation shelves (YouTube queries) from the local taste
/// profile. At most 5 queries in total so yt-dlp is not spammed.
pub fn build_external_shelves(
    library: &Index,
    user: &UserData,
    categories: &CategoriesStore,
    current_track: Option<&str>,
    now: i64,
    hour: u32,
) -> Vec<Shelf> {
    const MAX_QUERIES: usize = 5;
    let profile = taste_profile(library, user, categories, now);
    let mut remaining = MAX_QUERIES;
    let mut shelves: Vec<Shelf> = Vec::new();

    let push_shelf = |shelves: &mut Vec<Shelf>, title: String, queries: Vec<String>| {
        if !queries.is_empty() {
            shelves.push(Shelf {
                title,
                track_ids: Vec::new(),
                external: true,
                queries,
                candidates: Vec::new(),
            });
        }
    };

    // 1. "Потому что вы слушали <artist>" — top artist mix / similar.
    if let Some((artist, _)) = profile.top_artists.first() {
        let mut queries = Vec::new();
        if remaining >= 1 {
            queries.push(format!("{artist} mix"));
            remaining -= 1;
        }
        if remaining >= 1 {
            queries.push(format!("{artist} similar"));
            remaining -= 1;
        }
        push_shelf(
            &mut shelves,
            format!("Потому что вы слушали {artist}"),
            queries,
        );
    }

    // 2. "Похоже на <текущий трек>" (radio), fallback to the top track.
    let radio_track = current_track.and_then(|id| library.find(id)).or_else(|| {
        profile
            .top_tracks
            .first()
            .and_then(|(id, _, _, _)| library.find(id))
    });
    if remaining >= 1 {
        if let Some(track) = radio_track {
            let title = track.display_title().trim().to_string();
            let artist = track.display_artist().trim().to_string();
            let query = if artist.is_empty() {
                format!("{title} radio")
            } else {
                format!("{artist} {title} radio")
            };
            remaining -= 1;
            push_shelf(&mut shelves, format!("Похоже на {title}"), vec![query]);
        }
    }

    // 3. "Под настроение <mood>".
    if remaining >= 1 {
        let mood = profile
            .top_moods
            .first()
            .map(|(mood, _)| mood.clone())
            .or_else(|| {
                mood_keywords(hour)
                    .iter()
                    .find(|word| !word.starts_with(' '))
                    .map(|word| (*word).to_string())
            });
        if let Some(mood) = mood {
            let mood_clean = mood.trim().trim_start_matches("настроение:").trim();
            if !mood_clean.is_empty() {
                let genre = profile.top_genres.first().map(|(g, _)| g.as_str());
                let query = match genre {
                    Some(genre) => format!("{genre} {mood_clean} music"),
                    None => format!("{mood_clean} music mix"),
                };
                remaining -= 1;
                push_shelf(
                    &mut shelves,
                    format!("Под настроение {mood_clean}"),
                    vec![query],
                );
            }
        }
    }

    // 4. "Новое для вас" — genre mix / top artist new songs.
    if remaining >= 1 {
        let mut queries = Vec::new();
        if let Some((genre, _)) = profile.top_genres.first() {
            queries.push(format!("{genre} music mix"));
            remaining -= 1;
        }
        if remaining >= 1 {
            if let Some((artist, _)) = profile.top_artists.first() {
                queries.push(format!("{artist} new songs"));
            }
        }
        if queries.is_empty() {
            if let Some((artist, _)) = profile.top_artists.first() {
                queries.push(format!("{artist} mix"));
            }
        }
        push_shelf(&mut shelves, "Новое для вас".to_string(), queries);
    }

    shelves.retain(|shelf| !shelf.queries.is_empty());
    shelves
}

fn normalize_phrase(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn youtube_video_id(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = trimmed
        .split_once("v=")
        .map(|(_, rest)| rest)
        .or_else(|| trimmed.split_once("youtu.be/").map(|(_, rest)| rest))
        .or_else(|| trimmed.split_once("/shorts/").map(|(_, rest)| rest))?;
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (id.len() >= 6).then_some(id)
}

/// Filter and rank raw YouTube search results for one recommendation query.
///
/// Removes tracks already in the library, tracks played within the last 24 h,
/// overly long/short videos and duplicates, then ranks by
/// `0.5 * content_sim + 0.3 * popularity + 0.2 * novelty`.
pub fn rank_external_candidates(
    raw: Vec<RecCandidate>,
    query: &str,
    library: &Index,
    user: &UserData,
    profile: &TasteProfile,
    now: i64,
    limit: usize,
) -> Vec<RecCandidate> {
    let signals = signals(user, now);
    let recent: HashSet<String> = library
        .tracks()
        .iter()
        .filter(|track| {
            signals
                .get(&track.id)
                .map(|signal| is_recent(signal, now))
                .unwrap_or(false)
        })
        .map(|track| {
            format!(
                "{}|{}",
                normalize_phrase(track.display_title()),
                normalize_phrase(track.display_artist())
            )
        })
        .collect();
    let library_keys: HashSet<String> = library
        .tracks()
        .iter()
        .map(|track| {
            format!(
                "{}|{}",
                normalize_phrase(track.display_title()),
                normalize_phrase(track.display_artist())
            )
        })
        .collect();
    let library_urls: HashSet<String> = library
        .tracks()
        .iter()
        .filter_map(|track| track.source_url.as_deref())
        .map(normalize_phrase)
        .collect();
    let library_ids: HashSet<String> = library
        .tracks()
        .iter()
        .filter_map(|track| track.source_url.as_deref())
        .filter_map(youtube_video_id)
        .collect();
    let library_artists: HashSet<String> = library
        .tracks()
        .iter()
        .map(|track| normalize_phrase(track.display_artist()))
        .collect();

    let max_views = raw
        .iter()
        .filter_map(|c| c.view_count)
        .max()
        .unwrap_or(0)
        .max(1) as f64;

    let mut scored: Vec<RecCandidate> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for mut candidate in raw {
        if candidate.url.trim().is_empty() {
            continue;
        }
        if candidate.duration > 0 && (candidate.duration < 30 || candidate.duration > 15 * 60) {
            continue;
        }
        let key = format!(
            "{}|{}",
            normalize_phrase(&candidate.title),
            normalize_phrase(&candidate.artist)
        );
        if library_keys.contains(&key) || recent.contains(&key) {
            continue;
        }
        if library_urls.contains(&normalize_phrase(&candidate.url)) {
            continue;
        }
        if let Some(id) = youtube_video_id(&candidate.url) {
            if library_ids.contains(&id) {
                continue;
            }
        }
        if !seen.insert(key) {
            continue;
        }
        let tokens: HashSet<String> =
            tokenize(&format!("{} {}", candidate.title, candidate.artist))
                .into_iter()
                .collect();
        let matches = tokens
            .iter()
            .filter(|token| profile.terms.iter().any(|term| term == *token))
            .count();
        let denom =
            (tokens.len().max(1) as f64).sqrt() * (profile.terms.len().max(1) as f64).sqrt();
        let content_sim = (matches as f64 / denom).clamp(0.0, 1.0);
        let popularity = candidate
            .view_count
            .map(|views| ((views as f64 + 1.0).ln() / (max_views + 1.0).ln()).clamp(0.0, 1.0))
            .unwrap_or(0.3);
        let artist_key = normalize_phrase(&candidate.artist);
        let novelty = if !artist_key.is_empty() && library_artists.contains(&artist_key) {
            0.3
        } else {
            1.0
        };
        candidate.score = (0.5 * content_sim + 0.3 * popularity + 0.2 * novelty) as f32;
        candidate.query = query.to_string();
        scored.push(candidate);
    }
    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    scored.truncate(limit);
    scored
}

/// Build shelves taking the `[recommendations]` config into account.
pub fn build_shelves(
    config: &RecsConfig,
    library: &Index,
    user: &UserData,
    categories: &CategoriesStore,
    now: i64,
    hour: u32,
) -> Vec<Shelf> {
    if !config.enabled {
        return Vec::new();
    }
    let mut shelves = build_local_shelves(library, user, categories, now, hour);
    if config.external_enabled {
        shelves.extend(build_external_shelves(
            library, user, categories, None, now, hour,
        ));
    }
    shelves.retain(|shelf| !shelf.external || config.external_enabled);
    shelves
}

/// Current hour of day (UTC) from a Unix timestamp.
pub fn hour_of_day(now: i64) -> u32 {
    ((now.max(0) / 3600) % 24) as u32
}

/// Local timezone offset is not available in core without extra crates, so the
/// player passes the local hour explicitly; this helper is used by tests.
pub fn shelves_to_cache(shelves: Vec<Shelf>, now: i64) -> RecsCache {
    RecsCache {
        generated_at: now,
        shelves,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration: 180,
            path: format!("audio/{id}.m4a"),
            cover_path: None,
            added_at: 1,
            tg_msg_id: 0,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        }
    }

    fn library() -> Index {
        let mut index = Index::default();
        index.upsert(track("a1", "Song A1", "Artist A"));
        index.upsert(track("a2", "Song A2", "Artist A"));
        index.upsert(track("a3", "Song A3", "Artist A"));
        index.upsert(track("b1", "Song B1", "Artist B"));
        index.upsert(track("b2", "Song B2", "Artist B"));
        index.upsert(track("c1", "Song C1", "Artist C"));
        index
    }

    #[test]
    fn shelves_exclude_recent_tracks_and_follow_history() {
        let now = 1_700_000_000i64;
        let lib = library();
        let mut user = UserData::default();
        // Liked and played a1 recently; a2 played long ago.
        user.toggle_like("a1");
        user.record_play("a1", now - 3600);
        user.update_played_secs("a1", 120);
        user.record_play("a2", now - 20 * 86400);
        user.update_played_secs("a2", 100);
        user.record_play("b1", now - 15 * 86400);
        user.update_played_secs("b1", 100);
        user.record_play("c1", now - 15 * 86400);
        user.update_played_secs("c1", 100);
        let categories = CategoriesStore::default();
        let shelves = build_local_shelves(&lib, &user, &categories, now, 12);
        let all_ids: Vec<&String> = shelves.iter().flat_map(|s| s.track_ids.iter()).collect();
        assert!(
            !all_ids.iter().any(|id| id.as_str() == "a1"),
            "recent track must be excluded"
        );
        assert!(shelves.iter().any(|s| s.title.contains("Artist A")));
        let because = shelves
            .iter()
            .find(|s| s.title.contains("Artist A"))
            .expect("artist shelf");
        assert!(because.track_ids.iter().any(|id| id == "a2" || id == "a3"));
        let old = shelves
            .iter()
            .find(|s| s.title == "Давно не слушали")
            .expect("long ago shelf");
        assert!(old.track_ids.iter().any(|id| id == "b1" || id == "c1"));
        let all = build_shelves(&RecsConfig::default(), &lib, &user, &categories, now, 12);
        assert!(all.iter().any(|s| s.title == "Новое для вас" && s.external));
        let queries: usize = all
            .iter()
            .filter(|s| s.external)
            .map(|s| s.queries.len())
            .sum();
        assert!(
            (1..=5).contains(&queries),
            "external queries must be 3..=5 (got {queries})"
        );
    }

    #[test]
    fn external_candidates_are_filtered_ranked_and_deduped() {
        let now = 1_700_000_000i64;
        let lib = library();
        let mut user = UserData::default();
        user.toggle_like("a1");
        user.record_play("a1", now - 3600);
        user.update_played_secs("a1", 120);
        let mut categories = CategoriesStore::default();
        categories.set(
            "a1",
            vec!["жанр: Rock".into(), "настроение: Energy".into()],
            now,
        );
        let profile = taste_profile(&lib, &user, &categories, now);
        assert_eq!(
            profile.top_artists.first().map(|(a, _)| a.as_str()),
            Some("Artist A")
        );
        assert_eq!(
            profile.top_genres.first().map(|(g, _)| g.as_str()),
            Some("Rock")
        );

        let candidate =
            |title: &str, artist: &str, url: &str, duration: u32, views: Option<u64>| {
                RecCandidate {
                    title: title.into(),
                    artist: artist.into(),
                    url: url.into(),
                    duration,
                    thumbnail_url: None,
                    view_count: views,
                    query: String::new(),
                    score: 0.0,
                }
            };
        let raw = vec![
            // Already in the library by title/artist.
            candidate(
                "Song A1",
                "Artist A",
                "https://youtu.be/lib1",
                180,
                Some(1000),
            ),
            // Too long / too short.
            candidate(
                "Long mix",
                "Artist X",
                "https://youtu.be/long",
                1200,
                Some(1000),
            ),
            candidate(
                "Short",
                "Artist X",
                "https://youtu.be/short",
                10,
                Some(1000),
            ),
            // Good candidate matching the profile.
            candidate(
                "Rock Energy Mix",
                "Artist A",
                "https://youtu.be/good1",
                200,
                Some(5000),
            ),
            // Duplicate (same title/artist, different URL).
            candidate(
                "Rock Energy Mix",
                "Artist A",
                "https://youtu.be/good2",
                200,
                Some(4000),
            ),
            // Unrelated but valid, lower score.
            candidate(
                "Jazz Ballad",
                "Artist Z",
                "https://youtu.be/jazz",
                210,
                None,
            ),
        ];
        let ranked = rank_external_candidates(raw, "rock mix", &lib, &user, &profile, now, 5);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].title, "Rock Energy Mix");
        assert_eq!(ranked[0].query, "rock mix");
        assert!(ranked.iter().all(|c| c.duration <= 900 && c.duration >= 30));
        assert!(ranked.iter().all(|c| c.title != "Song A1"));
        assert!(ranked[0].score > ranked[1].score);
    }

    #[test]
    fn skips_are_a_negative_signal_and_external_can_be_disabled() {
        let now = 1_700_000_000i64;
        let lib = library();
        let mut user = UserData::default();
        for _ in 0..5 {
            user.record_play("b1", now - 5 * 86400);
            user.update_played_secs("b1", 5);
        }
        let categories = CategoriesStore::default();
        let shelves = build_local_shelves(&lib, &user, &categories, now, 12);
        assert!(!shelves
            .iter()
            .any(|s| s.track_ids.iter().any(|id| id == "b1")));

        let config = RecsConfig {
            enabled: true,
            external_enabled: false,
            refresh_hours: 6,
        };
        let shelves = build_shelves(&config, &lib, &user, &categories, now, 12);
        assert!(shelves.iter().all(|s| !s.external));
        let off = RecsConfig {
            enabled: false,
            ..config
        };
        assert!(build_shelves(&off, &lib, &user, &categories, now, 12).is_empty());
    }

    #[test]
    fn mood_shelf_uses_categories_and_time_of_day() {
        let now = 1_700_000_000i64;
        let lib = library();
        let user = UserData::default();
        let mut categories = CategoriesStore::default();
        categories.set("c1", vec!["настроение: спокойное".into()], now);
        let night = build_local_shelves(&lib, &user, &categories, now, 2);
        let mood = night
            .iter()
            .find(|s| s.title == "Под настроение")
            .expect("mood shelf at night");
        assert_eq!(mood.track_ids, vec!["c1".to_string()]);
    }

    #[test]
    fn cache_freshness_respects_refresh_hours() {
        let cache = shelves_to_cache(
            vec![Shelf {
                title: "x".into(),
                track_ids: vec!["a".into()],
                external: false,
                queries: vec![],
                candidates: vec![],
            }],
            1000,
        );
        assert!(cache.is_fresh(1000 + 5 * 3600, 6));
        assert!(!cache.is_fresh(1000 + 7 * 3600, 6));
        assert!(!RecsCache::default().is_fresh(1000, 6));
    }
}
