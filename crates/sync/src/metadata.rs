use std::path::Path;

use anyhow::{Context, Result};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;

/// Cover art extracted from an audio tag.
#[derive(Debug, Clone)]
pub struct CoverArt {
    pub bytes: Vec<u8>,
    /// `jpg` or `png` (formats the player can decode).
    pub extension: &'static str,
}

/// Metadata read from ID3/Vorbis/FLAC/MP4 tags. Every field is optional
/// because Telegram files often have incomplete tags.
#[derive(Debug, Clone, Default)]
pub struct ExtractedMetadata {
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
pub fn extract_metadata(path: &Path) -> Result<ExtractedMetadata> {
    let tagged = lofty::read_from_path(path)
        .with_context(|| format!("не удалось прочитать теги {}", path.display()))?;

    let duration_secs = tagged
        .properties()
        .duration()
        .as_secs()
        .min(u32::MAX as u64) as u32;
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(ExtractedMetadata {
            duration_secs,
            ..ExtractedMetadata::default()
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

    Ok(ExtractedMetadata {
        title: clean(tag.title()),
        artist: clean(tag.artist()),
        album: clean(tag.album()),
        duration_secs,
        cover,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_silence(seconds: u32, sample_rate: u32) -> Vec<u8> {
        let samples = seconds * sample_rate;
        let data_len = samples * 2;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(44 + data_len as usize, 0);
        out
    }

    #[test]
    fn reads_duration_from_untagged_wav() {
        let dir = std::env::temp_dir().join(format!("minispot-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("silence.wav");
        std::fs::write(&path, wav_silence(2, 8000)).expect("write wav");

        let meta = extract_metadata(&path).expect("parse wav");
        assert_eq!(meta.duration_secs, 2);
        assert!(meta.title.is_none());
        assert!(meta.artist.is_none());
        assert!(meta.cover.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(extract_metadata(Path::new("/definitely/not/here.mp3")).is_err());
    }
}
