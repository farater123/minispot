use std::path::PathBuf;

use thiserror::Error;

/// Errors returned by the shared domain layer.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("failed to access {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid JSON in {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("playlist name cannot be empty")]
    EmptyPlaylistName,

    #[error("playlist not found: {0}")]
    PlaylistNotFound(String),
}
