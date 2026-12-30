//! Shared domain model and pure logic for minispot.
//!
//! The crate has no I/O beyond reading/writing JSON files, no async runtime and
//! no platform-specific code, so it is cheap to reuse from both binaries and to
//! cover with unit tests.

#![forbid(unsafe_code)]

pub mod ai;
mod categories;
pub mod config;
mod error;
pub mod http;
pub mod import;
mod library;
mod playlist;
mod queue;
pub mod recommendations;
mod search;
mod storage;
mod track;
mod user_data;

pub use ai::{AiCache, AiClient, AiError, Candidate, CandidateSource};
pub use categories::{category_kind, CategoriesStore, Category, CategoryGroup};
pub use config::{
    mask_secret, provider_defaults, provider_label, validate_ai_base_url, AiConfig, AiKey,
    AudioQuality, Config, ImportConfig, Paths, RecsConfig, TelegramConfig, TrackEndBehavior,
    UiConfig, AI_PROVIDERS, DEFAULT_AI_BASE_URL, DEFAULT_AI_KEY_ENV, DEFAULT_AI_MODEL,
    DEFAULT_AI_PROVIDER,
};
pub use error::CoreError;
pub use import::{Manifest, ManifestEntry};
pub use library::{Index, Library};
pub use playlist::Playlist;
pub use queue::{PlayQueue, QueueChange, RepeatMode};
pub use recommendations::{
    build_external_shelves, build_local_shelves, build_shelves, hour_of_day,
    rank_external_candidates, shelves_to_cache, taste_profile, RecCandidate, RecsCache, Shelf,
    TasteProfile, RECENT_WINDOW_SECS,
};
pub use search::{filter_tracks, fuzzy_score, search_tracks, sort_tracks, track_match_score};
pub use storage::{read_json, write_json_atomic};
pub use track::{format_duration, Track};
pub use user_data::{HistoryEntry, SortKey, ThemeMode, UserData};

/// Maximum number of entries kept in the listening history.
pub const HISTORY_LIMIT: usize = 100;

/// Current Unix timestamp in seconds. Returns 0 if the system clock is before
/// the epoch, which is harmless for ordering purposes.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
