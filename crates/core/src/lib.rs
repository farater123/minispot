//! Shared domain model and pure logic for minispot.
//!
//! The crate has no I/O beyond reading/writing JSON files, no async runtime and
//! no platform-specific code, so it is cheap to reuse from both binaries and to
//! cover with unit tests.

#![forbid(unsafe_code)]

mod error;
mod library;
mod playlist;
mod queue;
mod search;
mod storage;
mod track;
mod user_data;

pub use error::CoreError;
pub use library::{Index, Library};
pub use playlist::Playlist;
pub use queue::{PlayQueue, QueueChange, RepeatMode};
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
