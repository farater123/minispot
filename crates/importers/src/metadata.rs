//! Tag reading and content hashing for downloaded files.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use sha2::{Digest, Sha256};

/// Cover art extracted from an audio tag.
#[derive(Debug, Clone)]
pub struct CoverArt {
    pub bytes: Vec<u8>,
    /// `jpg` or `png`.
    pub extension: &'static str,
}

/// Metadata read from ID3/Vorbis/FLAC/MP4 tags.
#[derive(Debug, Clone, Default)]
pub struct TagInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_secs: u32,
    pub cover: Option<CoverArt>,
}

fn clean(value: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Read tags, duration and embedded cover from an audio file.
pub fn extract_tags(path: &Path) -> Result<TagInfo> {
    let tagged = lofty::read_from_path(path)
        .with_context(|| format!("не удалось прочитать теги {}", path.display()))?;
    let duration_secs = tagged
        .properties()
        .duration()
        .as_secs()
        .min(u32::MAX as u64) as u32;
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(TagInfo {
            duration_secs,
            ..TagInfo::default()
        });
    };
    let cover = tag.pictures().iter().find_map(|picture| {
        let extension = match picture.mime_type().and_then(|mime| mime.ext()) {
            Some("jpg") | Some("jpeg") => "jpg",
            Some("png") => "png",
            _ => return None,
        };
        let bytes = picture.data();
        if bytes.is_empty() {
            None
        } else {
            Some(CoverArt {
                bytes: bytes.to_vec(),
                extension,
            })
        }
    });
    Ok(TagInfo {
        title: clean(tag.title()),
        artist: clean(tag.artist()),
        album: clean(tag.album()),
        duration_secs,
        cover,
    })
}

/// SHA-256 of a file as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        File::open(path).with_context(|| format!("не удалось открыть {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .with_context(|| format!("не удалось прочитать {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Stable short identifier derived from a source URL or match query.
pub fn track_id_for(key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.trim().to_lowercase().as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!("imp_{}", &digest[..16])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_stable_and_short_ids_are_deterministic() {
        let dir = std::env::temp_dir().join(format!("minispot-hash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("file.bin");
        std::fs::write(&path, b"hello world").expect("write");
        let hash = sha256_file(&path).expect("hash");
        assert_eq!(
            hash,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
        assert_eq!(
            track_id_for("https://youtu.be/ABC"),
            track_id_for("https://youtu.be/abc")
        );
        assert_ne!(track_id_for("a"), track_id_for("b"));
        assert!(track_id_for("a").starts_with("imp_"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
