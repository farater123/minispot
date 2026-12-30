//! Online streaming: yt-dlp resolves a direct audio URL, the player downloads
//! it into `cache/streams/` and starts playing as soon as ~256 KiB are on disk
//! (the decoder blocks on the growing file until the download finishes).
//! The cache is an LRU bounded by `[import] cache_limit_mb` (default 2 GiB).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::Context;
use minispot_core::http;
use minispot_importers::{stream_url, ImporterConfig};

/// Start playback after this many bytes have been written to the cache file.
pub const START_THRESHOLD: u64 = 256 * 1024;

/// Events sent from the stream worker to the UI thread.
#[derive(Debug)]
pub enum StreamEvent {
    Progress {
        id: String,
        bytes: u64,
        total: Option<u64>,
    },
    /// Enough data is on disk (or the file is fully cached): start playback.
    Ready {
        id: String,
        path: PathBuf,
        duration: u32,
    },
    Completed {
        id: String,
        path: PathBuf,
    },
    Failed {
        id: String,
        message: String,
    },
}

/// Everything the worker needs for one online track.
pub struct StreamRequest {
    pub id: String,
    /// Watch URL, page URL or `ytsearch1:...` input for yt-dlp.
    pub input: String,
    pub cache_dir: PathBuf,
    pub limit_mb: u64,
    pub importer: ImporterConfig,
    pub done: Arc<AtomicBool>,
    pub failed: Arc<AtomicBool>,
}

/// `library/cache/streams`.
pub fn streams_dir(library_root: &Path) -> PathBuf {
    library_root.join("cache").join("streams")
}

/// Extract the 11-character YouTube video id from common URL shapes.
pub fn youtube_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let rest = trimmed
        .split_once("v=")
        .map(|(_, rest)| rest)
        .or_else(|| trimmed.split_once("youtu.be/").map(|(_, rest)| rest))
        .or_else(|| trimmed.split_once("/shorts/").map(|(_, rest)| rest))
        .or_else(|| trimmed.split_once("/embed/").map(|(_, rest)| rest))?;
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if id.len() >= 6 {
        Some(id)
    } else {
        None
    }
}

/// Stable cache key for an arbitrary input.
pub fn cache_key(input: &str) -> String {
    if let Some(id) = youtube_id(input) {
        return format!("yt_{id}");
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("s_{hash:016x}")
}

fn find_cached(dir: &Path, id: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with(id) {
            continue;
        }
        if name.ends_with(".done") || name.ends_with(".part") {
            continue;
        }
        let done_marker = path.with_extension(format!(
            "{}.done",
            path.extension().and_then(|e| e.to_str()).unwrap_or("bin")
        ));
        if done_marker.is_file() && path.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            return Some(path);
        }
    }
    None
}

fn done_marker(path: &Path) -> PathBuf {
    path.with_extension(format!(
        "{}.done",
        path.extension().and_then(|e| e.to_str()).unwrap_or("bin")
    ))
}

/// Remove least-recently-used cached streams until the total size fits
/// `limit_mb`. The file passed as `keep` is never removed.
pub fn cleanup_cache(dir: &Path, limit_mb: u64, keep: &Path) {
    let limit = limit_mb.max(1) * 1024 * 1024;
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".done") || name.ends_with(".part") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        total += meta.len();
        files.push((path, meta.len(), modified));
    }
    if total <= limit {
        return;
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in files {
        if total <= limit {
            break;
        }
        if path == keep {
            continue;
        }
        let marker = done_marker(&path);
        if fs::remove_file(&path).is_ok() {
            let _ = fs::remove_file(&marker);
            total = total.saturating_sub(len);
        }
    }
}

enum DownloadError {
    /// HTTP 403/410: the direct URL expired, resolve it again.
    Expired,
    Other(String),
}

/// Spawn the download worker for one online track.
pub fn spawn_stream(request: StreamRequest, tx: Sender<StreamEvent>, ctx: Context) {
    thread::spawn(move || {
        let id = request.id.clone();
        let dir = request.cache_dir.clone();
        if let Err(err) = fs::create_dir_all(&dir) {
            request.failed.store(true, Ordering::SeqCst);
            let _ = tx.send(StreamEvent::Failed {
                id,
                message: format!("не удалось создать {}: {err}", dir.display()),
            });
            ctx.request_repaint();
            return;
        }
        if let Some(path) = find_cached(&dir, &request.id) {
            let _ = tx.send(StreamEvent::Ready {
                id: request.id.clone(),
                path: path.clone(),
                duration: 0,
            });
            let _ = tx.send(StreamEvent::Completed {
                id: request.id.clone(),
                path,
            });
            request.done.store(true, Ordering::SeqCst);
            ctx.request_repaint();
            return;
        }

        let mut attempts = 0u32;
        let outcome = loop {
            let info = match stream_url(&request.input, &request.importer) {
                Ok(info) => info,
                Err(err) => break Err(format!("{err:#}")),
            };
            let path = dir.join(format!("{}.{}", request.id, info.ext));
            match download_stream(&request, &info, &path, &tx, &ctx) {
                Ok(()) => {
                    let _ = fs::write(done_marker(&path), b"ok");
                    cleanup_cache(&dir, request.limit_mb, &path);
                    break Ok((path, info.duration));
                }
                Err(DownloadError::Expired) if attempts == 0 => {
                    attempts += 1;
                    let _ = fs::remove_file(&path);
                    continue;
                }
                Err(DownloadError::Expired) => {
                    let _ = fs::remove_file(&path);
                    break Err(
                        "ссылка на поток истекла (HTTP 403) — попробуйте ещё раз".to_string()
                    );
                }
                Err(DownloadError::Other(message)) => {
                    let _ = fs::remove_file(&path);
                    break Err(message);
                }
            }
        };

        match outcome {
            Ok((path, duration)) => {
                request.done.store(true, Ordering::SeqCst);
                let _ = tx.send(StreamEvent::Ready {
                    id: request.id.clone(),
                    path: path.clone(),
                    duration,
                });
                let _ = tx.send(StreamEvent::Completed {
                    id: request.id.clone(),
                    path,
                });
            }
            Err(message) => {
                request.failed.store(true, Ordering::SeqCst);
                let _ = tx.send(StreamEvent::Failed {
                    id: request.id.clone(),
                    message,
                });
            }
        }
        ctx.request_repaint();
    });
}

fn download_stream(
    request: &StreamRequest,
    info: &minispot_importers::StreamInfo,
    path: &Path,
    tx: &Sender<StreamEvent>,
    ctx: &Context,
) -> Result<(), DownloadError> {
    let client = http::blocking_client(Duration::from_secs(900)).map_err(DownloadError::Other)?;
    let mut http_request = client.get(&info.url);
    for (key, value) in &info.headers {
        http_request = http_request.header(key, value);
    }
    let mut response = http_request
        .send()
        .map_err(|err| DownloadError::Other(format!("не удалось открыть поток: {err}")))?;
    let status = response.status();
    if status.as_u16() == 403 || status.as_u16() == 410 {
        return Err(DownloadError::Expired);
    }
    if !status.is_success() {
        return Err(DownloadError::Other(format!(
            "сервер вернул HTTP {} при загрузке потока",
            status.as_u16()
        )));
    }
    let total = response.content_length();
    let mut file = File::create(path)
        .map_err(|err| DownloadError::Other(format!("не удалось создать файл кэша: {err}")))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut ready_sent = false;
    let mut last_progress = Instant::now();
    let _ = tx.send(StreamEvent::Progress {
        id: request.id.clone(),
        bytes: 0,
        total,
    });
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|err| DownloadError::Other(format!("обрыв потока: {err}")))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .and_then(|_| file.flush())
            .map_err(|err| DownloadError::Other(format!("ошибка записи кэша: {err}")))?;
        received += read as u64;
        if !ready_sent && received >= START_THRESHOLD {
            ready_sent = true;
            let _ = tx.send(StreamEvent::Ready {
                id: request.id.clone(),
                path: path.to_path_buf(),
                duration: info.duration,
            });
            ctx.request_repaint();
        }
        if last_progress.elapsed() >= Duration::from_millis(250) {
            last_progress = Instant::now();
            let _ = tx.send(StreamEvent::Progress {
                id: request.id.clone(),
                bytes: received,
                total,
            });
            ctx.request_repaint();
        }
    }
    let _ = tx.send(StreamEvent::Progress {
        id: request.id.clone(),
        bytes: received,
        total,
    });
    if !ready_sent {
        let _ = tx.send(StreamEvent::Ready {
            id: request.id.clone(),
            path: path.to_path_buf(),
            duration: info.duration,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_youtube_ids_and_cache_keys() {
        assert_eq!(
            youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            youtube_id("https://youtu.be/dQw4w9WgXcQ?t=1").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(cache_key("https://youtu.be/dQw4w9WgXcQ"), "yt_dQw4w9WgXcQ");
        assert!(cache_key("ytsearch1:test").starts_with("s_"));
    }

    #[test]
    fn cache_cleanup_removes_oldest_files_but_keeps_current() {
        let dir = std::env::temp_dir().join(format!("minispot-streams-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let a = dir.join("a.m4a");
        let b = dir.join("b.m4a");
        let keep = dir.join("c.m4a");
        fs::write(&a, vec![0u8; 2 * 1024 * 1024]).expect("write");
        thread::sleep(Duration::from_millis(30));
        fs::write(&b, vec![0u8; 2 * 1024 * 1024]).expect("write");
        thread::sleep(Duration::from_millis(30));
        fs::write(&keep, vec![0u8; 2 * 1024 * 1024]).expect("write");
        cleanup_cache(&dir, 5, &keep);
        assert!(!a.exists(), "oldest file should be removed");
        assert!(b.exists() && keep.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
