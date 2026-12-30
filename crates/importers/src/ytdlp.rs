//! `yt-dlp` subprocess wrapper: metadata resolution, search and download.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use minispot_core::AudioQuality;
use serde_json::Value;

use crate::{ImporterConfig, ResolvedTrack, TrackImporter};

/// Maximum number of yt-dlp processes running at the same time.
const MAX_CONCURRENT: usize = 2;
/// Default timeout for metadata/search/stream-url calls.
const QUERY_TIMEOUT: Duration = Duration::from_secs(120);
/// Timeout for `yt-dlp -U`.
const UPDATE_TIMEOUT: Duration = Duration::from_secs(300);

struct ProcessGate {
    running: Mutex<usize>,
    freed: Condvar,
}

fn process_gate() -> &'static ProcessGate {
    static GATE: OnceLock<ProcessGate> = OnceLock::new();
    GATE.get_or_init(|| ProcessGate {
        running: Mutex::new(0),
        freed: Condvar::new(),
    })
}

/// RAII slot limiting concurrent yt-dlp processes to `MAX_CONCURRENT`.
struct GatePermit;

impl GatePermit {
    fn acquire() -> Self {
        let gate = process_gate();
        let mut running = gate.running.lock().unwrap_or_else(|e| e.into_inner());
        while *running >= MAX_CONCURRENT {
            running = gate.freed.wait(running).unwrap_or_else(|e| e.into_inner());
        }
        *running += 1;
        GatePermit
    }
}

impl Drop for GatePermit {
    fn drop(&mut self) {
        let gate = process_gate();
        let mut running = gate.running.lock().unwrap_or_else(|e| e.into_inner());
        *running = running.saturating_sub(1);
        gate.freed.notify_one();
    }
}

/// Direct audio stream info returned by `yt-dlp --dump-single-json`.
#[derive(Debug, Clone)]
pub struct StreamInfo {
    /// Direct media URL (may expire; re-resolve on HTTP 403).
    pub url: String,
    /// Container extension: `m4a`, `webm`, `opus`, ...
    pub ext: String,
    /// HTTP headers required by the CDN (User-Agent, Referer, ...).
    pub headers: BTreeMap<String, String>,
    pub title: String,
    pub duration: u32,
}

const KNOWN_AUDIO_EXTS: &[&str] = &[
    "mp3", "m4a", "webm", "opus", "ogg", "oga", "flac", "wav", "aac", "mp4",
];

/// Instructions shown when yt-dlp is missing.
pub fn install_hint(program: &str) -> String {
    format!(
        "yt-dlp не найден (программа «{program}»). Установите его: \
         `pip install -U yt-dlp` (или `sudo apt install yt-dlp`, \
         либо см. https://github.com/yt-dlp/yt-dlp#installation), затем укажите \
         путь в Настройках → Импорт → «Путь к yt-dlp» (или добавьте в PATH)."
    )
}

fn friendly_spawn_error(program: &str, err: &std::io::Error) -> anyhow::Error {
    if err.kind() == std::io::ErrorKind::NotFound {
        anyhow!(install_hint(program))
    } else {
        anyhow!("не удалось запустить {program}: {err}")
    }
}

/// Build a `Command` for yt-dlp with the directory containing the yt-dlp
/// binary prepended to `PATH`.
///
/// The app can download `deno` next to `yt-dlp` (user data `bin/`), and yt-dlp
/// only discovers a JS runtime (needed to solve YouTube's `nsig` challenge)
/// through `PATH` or an explicit `--js-runtimes` flag. Prepending the binary's
/// own directory makes the sibling runtime discoverable even when the app was
/// started from a desktop shortcut with a minimal `PATH`.
fn ytdlp_command(program: &str) -> Command {
    let mut command = Command::new(program);
    if let Some(parent) = Path::new(program)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        let current = std::env::var_os("PATH").unwrap_or_default();
        let paths = std::iter::once(parent.to_path_buf()).chain(std::env::split_paths(&current));
        if let Ok(joined) = std::env::join_paths(paths) {
            command.env("PATH", joined);
        }
    }
    command
}

/// Wrapper around the `yt-dlp` executable.
#[derive(Debug, Clone)]
pub struct YtDlp {
    pub program: String,
    pub ffmpeg: String,
    pub quality: AudioQuality,
}

impl YtDlp {
    pub fn new(config: &ImporterConfig) -> Self {
        Self {
            program: config.yt_dlp.clone(),
            ffmpeg: config.ffmpeg.clone(),
            quality: config.quality,
        }
    }

    /// Run `yt-dlp --version` and return the version, or a friendly error with
    /// installation instructions when the binary is unavailable.
    pub fn check_available(&self) -> Result<String, String> {
        let output = self
            .run_with_timeout(&["--version".to_string()], Duration::from_secs(20))
            .map_err(|err| err.to_string())?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "yt-dlp ({}) завершился с ошибкой: {}",
                self.program,
                stderr.trim().lines().last().unwrap_or("нет вывода")
            ));
        }
        let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if version.is_empty() {
            Err(format!("yt-dlp ({}) не вернул версию", self.program))
        } else {
            Ok(version)
        }
    }

    /// Run yt-dlp with a hard timeout and captured stdout/stderr. Limits the
    /// number of concurrent yt-dlp processes to two.
    fn run_with_timeout(&self, args: &[String], timeout: Duration) -> Result<std::process::Output> {
        let _permit = GatePermit::acquire();
        let mut child = ytdlp_command(&self.program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| friendly_spawn_error(&self.program, &err))?;
        let stdout_handle = child.stdout.take().map(|mut out| {
            std::thread::spawn(move || {
                let mut buffer = Vec::new();
                let _ = out.read_to_end(&mut buffer);
                buffer
            })
        });
        let stderr_handle = child.stderr.take().map(|mut err| {
            std::thread::spawn(move || {
                let mut buffer = Vec::new();
                let _ = err.read_to_end(&mut buffer);
                buffer
            })
        });
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        bail!(
                            "yt-dlp не ответил за {} с (таймаут) — проверьте соединение или отмените операцию",
                            timeout.as_secs()
                        );
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(err) => bail!("не удалось дождаться yt-dlp: {err}"),
            }
        };
        let stdout = stdout_handle
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        let stderr = stderr_handle
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }

    /// Update yt-dlp via `yt-dlp -U` and return its output summary.
    pub fn update(&self) -> Result<String> {
        let args = vec!["-U".to_string()];
        let output = self.run_with_timeout(&args, UPDATE_TIMEOUT)?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stdout
            .lines()
            .chain(stderr.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .rev()
            .take(3)
            .collect();
        let summary = tail.into_iter().rev().collect::<Vec<_>>().join(" | ");
        if !output.status.success() {
            bail!(
                "не удалось обновить yt-dlp: {}",
                if summary.is_empty() {
                    "неизвестная ошибка".to_string()
                } else {
                    summary
                }
            );
        }
        Ok(if summary.is_empty() {
            "yt-dlp обновлён".to_string()
        } else {
            summary
        })
    }

    /// Resolve a direct audio stream URL (used for online playback).
    /// Works for a watch URL, a search query (`ytsearch1:...`) or any
    /// yt-dlp-supported page.
    pub fn stream_url(&self, input: &str) -> Result<StreamInfo> {
        let input = input.trim();
        if input.is_empty() {
            bail!("Пустая ссылка для онлайн-прослушивания");
        }
        let args = vec![
            "--no-warnings".to_string(),
            "--no-playlist".to_string(),
            "--dump-single-json".to_string(),
            "-f".to_string(),
            "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio/best".to_string(),
            "--".to_string(),
            input.to_string(),
        ];
        let value = self.run_json(&args)?;
        let url = value
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| anyhow!("yt-dlp не вернул прямую ссылку на аудиопоток"))?
            .to_string();
        let ext = value
            .get("ext")
            .and_then(Value::as_str)
            .map(|ext| ext.trim().to_ascii_lowercase())
            .filter(|ext| KNOWN_AUDIO_EXTS.contains(&ext.as_str()))
            .unwrap_or_else(|| "m4a".to_string());
        let mut headers = BTreeMap::new();
        if let Some(map) = value.get("http_headers").and_then(Value::as_object) {
            for (key, val) in map {
                if let Some(val) = val.as_str() {
                    if !val.trim().is_empty() {
                        headers.insert(key.clone(), val.to_string());
                    }
                }
            }
        }
        let title = value
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let duration = value
            .get("duration")
            .and_then(Value::as_f64)
            .map(|d| d.max(0.0).round() as u32)
            .unwrap_or(0);
        Ok(StreamInfo {
            url,
            ext,
            headers,
            title,
            duration,
        })
    }

    fn run_json(&self, args: &[String]) -> Result<Value> {
        let output = self.run_with_timeout(args, QUERY_TIMEOUT)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail: Vec<&str> = stderr.trim().lines().rev().take(3).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            bail!(
                "yt-dlp не смог обработать ссылку: {}",
                if tail.is_empty() {
                    "неизвестная ошибка".to_string()
                } else {
                    tail.join(" | ")
                }
            );
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(stdout.trim())
            .with_context(|| format!("не удалось разобрать ответ yt-dlp: {}", preview(&stdout)))
    }

    /// Resolve a URL into a single track or a playlist/album.
    pub fn resolve(&self, url: &str) -> Result<ResolvedTrack> {
        let args = vec![
            "--no-warnings".to_string(),
            "--dump-single-json".to_string(),
            "--flat-playlist".to_string(),
            "--".to_string(),
            url.to_string(),
        ];
        let value = self.run_json(&args)?;
        let source = source_from_extractor(&value, url);
        let track = parse_entry(&value, url, &source);
        if track.entries.is_empty()
            && value.get("_type").and_then(Value::as_str) == Some("playlist")
        {
            // A playlist without entries (empty/private) is still a collection.
            return Ok(ResolvedTrack {
                title: track.title,
                source_url: url.to_string(),
                source,
                ..ResolvedTrack::default()
            });
        }
        Ok(track)
    }

    /// Search YouTube and return up to `limit` candidates.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<ResolvedTrack>> {
        Ok(self
            .search_detailed(query, limit)?
            .into_iter()
            .map(|(track, _)| track)
            .collect())
    }

    /// Like [`YtDlp::search`], but also returns `view_count` when YouTube
    /// provides it (used for ranking online recommendations).
    pub fn search_detailed(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<(ResolvedTrack, Option<u64>)>> {
        let query = query.trim();
        if query.is_empty() {
            bail!("Пустой поисковый запрос");
        }
        let limit = limit.clamp(1, 10);
        let target = format!("ytsearch{limit}:{query}");
        let args = vec![
            "--no-warnings".to_string(),
            "--dump-single-json".to_string(),
            "--flat-playlist".to_string(),
            "--".to_string(),
            target.clone(),
        ];
        let value = self.run_json(&args)?;
        let entries = value
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut results = Vec::new();
        for entry in entries {
            let mut track = parse_entry(&entry, &target, "youtube");
            if track.source_url.is_empty() {
                continue;
            }
            if track.thumbnail_url.is_none() {
                if let Some(id) = entry.get("id").and_then(Value::as_str) {
                    if !id.is_empty() {
                        track.thumbnail_url =
                            Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
                    }
                }
            }
            track.entries.clear();
            track.match_query = None;
            let view_count = entry.get("view_count").and_then(|value| {
                value
                    .as_u64()
                    .or_else(|| value.as_f64().filter(|v| *v >= 0.0).map(|v| v as u64))
            });
            results.push((track, view_count));
            if results.len() >= limit {
                break;
            }
        }
        Ok(results)
    }

    fn ffmpeg_available(&self) -> bool {
        Command::new(&self.ffmpeg)
            .arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    /// Download a track into `dest` (file stem; the extension is appended by
    /// yt-dlp). Returns the actual file path.
    pub fn download_with_progress(
        &self,
        track: &ResolvedTrack,
        dest: &Path,
        progress: &mut dyn FnMut(u8),
    ) -> Result<PathBuf> {
        let input = if track.source_url.trim().is_empty() {
            format!("ytsearch1:{}", track.search_query())
        } else {
            track.source_url.clone()
        };
        self.download_target(&input, dest, progress)
    }

    /// Search YouTube for `query` and download the first result.
    pub fn search_and_download(
        &self,
        query: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u8),
    ) -> Result<PathBuf> {
        let query = query.trim();
        if query.is_empty() {
            bail!("Пустой поисковый запрос для скачивания");
        }
        self.download_target(&format!("ytsearch1:{query}"), dest, progress)
    }

    fn download_target(
        &self,
        input: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u8),
    ) -> Result<PathBuf> {
        let stem = strip_audio_extension(dest);
        if let Some(parent) = stem.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("не удалось создать {}", parent.display()))?;
            }
        }
        let output_template = format!("{}.%(ext)s", stem.display());
        let mut args: Vec<String> = vec![
            "--no-warnings".into(),
            "--newline".into(),
            "--progress".into(),
            "--progress-template".into(),
            "download:%(progress._percent_str)s".into(),
            "--no-playlist".into(),
            "--print".into(),
            "after_move:filepath".into(),
        ];
        let use_mp3 = self.quality.kbps().is_some() && self.ffmpeg_available();
        if use_mp3 {
            args.push("-f".into());
            args.push("bestaudio/best".into());
            args.push("-x".into());
            args.push("--audio-format".into());
            args.push("mp3".into());
            if let Some(kbps) = self.quality.kbps() {
                args.push("--audio-quality".into());
                args.push(format!("{kbps}K"));
            }
        } else {
            let format = match self.quality.kbps() {
                Some(kbps) => format!("bestaudio[abr<={kbps}]/bestaudio/best"),
                None => "bestaudio[ext=m4a]/bestaudio/best".to_string(),
            };
            args.push("-f".into());
            args.push(format);
        }
        args.push("-o".into());
        args.push(output_template);
        args.push("--".into());
        args.push(input.to_string());

        let mut child = ytdlp_command(&self.program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| friendly_spawn_error(&self.program, &err))?;

        let stderr_handle = child.stderr.take().map(|mut stderr| {
            std::thread::spawn(move || {
                let mut buffer = String::new();
                let _ = stderr.read_to_string(&mut buffer);
                buffer
            })
        });

        let mut printed_path: Option<PathBuf> = None;
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(std::result::Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(percent) = parse_progress_line(trimmed) {
                    progress(percent.min(99));
                    continue;
                }
                if trimmed.starts_with('/') || trimmed.contains(std::path::MAIN_SEPARATOR) {
                    printed_path = Some(PathBuf::from(trimmed));
                }
            }
        }
        let status = child.wait().context("не удалось дождаться yt-dlp")?;
        let stderr = stderr_handle
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        if !status.success() {
            let tail: Vec<&str> = stderr.trim().lines().rev().take(3).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            bail!(
                "yt-dlp не смог скачать трек: {}",
                if tail.is_empty() {
                    "неизвестная ошибка".to_string()
                } else {
                    tail.join(" | ")
                }
            );
        }
        let path = printed_path
            .filter(|path| path.exists())
            .or_else(|| find_downloaded_file(&stem))
            .ok_or_else(|| anyhow!("yt-dlp завершился, но файл не найден: {}", stem.display()))?;
        progress(100);
        Ok(path)
    }
}

impl TrackImporter for YtDlp {
    fn name(&self) -> &'static str {
        "yt-dlp"
    }

    fn supports(&self, url: &str) -> bool {
        !crate::is_spotify(url) && crate::supports_url(url)
    }

    fn resolve(&self, url: &str) -> Result<ResolvedTrack> {
        YtDlp::resolve(self, url)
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
        YtDlp::download_with_progress(self, track, dest, progress)
    }
}

fn strip_audio_extension(path: &Path) -> PathBuf {
    let is_audio = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| KNOWN_AUDIO_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false);
    if is_audio {
        path.with_extension("")
    } else {
        path.to_path_buf()
    }
}

fn find_downloaded_file(stem: &Path) -> Option<PathBuf> {
    let parent = stem.parent()?;
    let name = stem.file_name()?.to_string_lossy().to_string();
    let prefix = format!("{name}.");
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.starts_with(&prefix) {
            let ext = file_name[prefix.len()..].to_ascii_lowercase();
            if KNOWN_AUDIO_EXTS.contains(&ext.as_str()) {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if best
                    .as_ref()
                    .map_or(true, |(best_size, _)| size > *best_size)
                {
                    best = Some((size, entry.path()));
                }
            }
        }
    }
    best.map(|(_, path)| path)
}

fn parse_progress_line(line: &str) -> Option<u8> {
    let candidate = line
        .strip_prefix("download:")
        .map(str::trim)
        .unwrap_or(line.trim());
    let percent = candidate.strip_suffix('%')?.trim();
    let value: f32 = percent.parse().ok()?;
    if value.is_finite() {
        Some(value.clamp(0.0, 100.0) as u8)
    } else {
        None
    }
}

fn preview(text: &str) -> String {
    let trimmed = text.trim();
    let mut out: String = trimmed.chars().take(200).collect();
    if trimmed.chars().count() > 200 {
        out.push('…');
    }
    out
}

fn clean_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn clean_artist(artist: Option<String>) -> String {
    let Some(artist) = artist else {
        return String::new();
    };
    let trimmed = artist.trim();
    let trimmed = trimmed.strip_suffix(" - Topic").unwrap_or(trimmed).trim();
    trimmed.to_string()
}

fn source_from_extractor(value: &Value, url: &str) -> String {
    let extractor = value
        .get("extractor_key")
        .or_else(|| value.get("extractor"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let host = url.to_ascii_lowercase();
    if extractor.contains("yandex") || host.contains("yandex") {
        "yandex".to_string()
    } else if extractor.contains("soundcloud") || host.contains("soundcloud") {
        "soundcloud".to_string()
    } else if extractor.contains("vk") || host.contains("vk.com") || host.contains("vkvideo") {
        "vk".to_string()
    } else if extractor.contains("youtube") || host.contains("youtu") {
        if host.contains("music.youtube") {
            "youtube_music".to_string()
        } else {
            "youtube".to_string()
        }
    } else if extractor.is_empty() {
        "web".to_string()
    } else {
        extractor
    }
}

fn entry_url(value: &Value, parent_url: &str, source: &str) -> String {
    for key in ["webpage_url", "original_url", "url"] {
        if let Some(url) = value.get(key).and_then(Value::as_str) {
            if url.starts_with("http://") || url.starts_with("https://") {
                return url.to_string();
            }
        }
    }
    if let Some(id) = value.get("id").and_then(Value::as_str) {
        if !id.is_empty() {
            if source.contains("youtube") {
                return format!("https://www.youtube.com/watch?v={id}");
            }
            if let Some(url) = value.get("url").and_then(Value::as_str) {
                if !url.is_empty() {
                    return url.to_string();
                }
            }
            return format!("{parent_url}#{id}");
        }
    }
    parent_url.to_string()
}

fn parse_entry(value: &Value, fallback_url: &str, source: &str) -> ResolvedTrack {
    let source = {
        let extractor_source = source_from_extractor(value, fallback_url);
        if extractor_source == "web" {
            source.to_string()
        } else {
            extractor_source
        }
    };
    let title = clean_text(value.get("title"))
        .or_else(|| clean_text(value.get("fulltitle")))
        .unwrap_or_else(|| "Без названия".to_string());
    let artist = clean_artist(
        clean_text(value.get("artist"))
            .or_else(|| clean_text(value.get("creator")))
            .or_else(|| clean_text(value.get("uploader")))
            .or_else(|| clean_text(value.get("channel"))),
    );
    let album = clean_text(value.get("album"));
    let duration = value
        .get("duration")
        .and_then(Value::as_f64)
        .filter(|d| d.is_finite() && *d > 0.0)
        .map(|d| d.round().min(u32::MAX as f64) as u32)
        .unwrap_or(0);
    let thumbnail_url = clean_text(value.get("thumbnail")).or_else(|| {
        value
            .get("thumbnails")
            .and_then(Value::as_array)
            .and_then(|list| list.last())
            .and_then(|thumb| clean_text(thumb.get("url")))
    });
    let source_url = entry_url(value, fallback_url, &source);

    let mut entries = Vec::new();
    if let Some(list) = value.get("entries").and_then(Value::as_array) {
        for entry in list {
            if entry.is_null() {
                continue;
            }
            let child_source = source_from_extractor(entry, &source_url);
            let child = parse_entry(entry, &source_url, &child_source);
            entries.push(child);
        }
    }

    ResolvedTrack {
        source,
        source_url,
        title,
        artist,
        album,
        duration,
        thumbnail_url,
        match_query: None,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_single_video_json() {
        let value = json!({
            "_type": "video",
            "id": "abc",
            "title": "Artist - Song",
            "uploader": "Artist - Topic",
            "duration": 213.4,
            "webpage_url": "https://www.youtube.com/watch?v=abc",
            "extractor_key": "Youtube",
            "thumbnail": "https://i.ytimg.com/vi/abc/hqdefault.jpg"
        });
        let track = parse_entry(&value, "https://www.youtube.com/watch?v=abc", "youtube");
        assert_eq!(track.source, "youtube");
        assert_eq!(track.title, "Artist - Song");
        assert_eq!(track.artist, "Artist");
        assert_eq!(track.duration, 213);
        assert_eq!(track.source_url, "https://www.youtube.com/watch?v=abc");
        assert!(track.thumbnail_url.is_some());
        assert!(!track.is_collection());
    }

    #[test]
    fn parses_flat_playlist_entries() {
        let value = json!({
            "_type": "playlist",
            "title": "My Mix",
            "webpage_url": "https://music.youtube.com/playlist?list=PL1",
            "extractor_key": "YoutubeTab",
            "entries": [
                {
                    "id": "a",
                    "title": "One",
                    "url": "https://www.youtube.com/watch?v=a",
                    "duration": 100,
                    "uploader": "U1"
                },
                {
                    "id": "b",
                    "title": "Two",
                    "url": "https://www.youtube.com/watch?v=b",
                    "duration": 200,
                    "uploader": "U2"
                }
            ]
        });
        let track = parse_entry(
            &value,
            "https://music.youtube.com/playlist?list=PL1",
            "youtube_music",
        );
        assert!(track.is_collection());
        assert_eq!(track.title, "My Mix");
        assert_eq!(track.entries.len(), 2);
        assert_eq!(
            track.entries[0].source_url,
            "https://www.youtube.com/watch?v=a"
        );
        assert_eq!(track.entries[1].duration, 200);
    }

    #[test]
    fn parses_progress_lines_and_extensions() {
        assert_eq!(parse_progress_line("  42.3%"), Some(42));
        assert_eq!(parse_progress_line("download: 100.0%"), Some(100));
        assert_eq!(parse_progress_line("/tmp/file.m4a"), None);
        assert_eq!(
            strip_audio_extension(Path::new("/a/b.mp3")),
            PathBuf::from("/a/b")
        );
        assert_eq!(
            strip_audio_extension(Path::new("/a/b")),
            PathBuf::from("/a/b")
        );
    }

    #[test]
    fn missing_binary_error_has_install_instructions() {
        let config = ImporterConfig {
            yt_dlp: "/definitely/missing/yt-dlp".into(),
            ..ImporterConfig::default()
        };
        let err = YtDlp::new(&config)
            .check_available()
            .expect_err("must fail");
        assert!(err.contains("pip install -U yt-dlp"), "{err}");
        assert!(err.contains("Настройках"), "{err}");
    }
}
