//! Background import queue and library-transfer preview logic.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;

use log::{info, warn};
use minispot_core::import::load_any_manifest;
use minispot_core::{unix_now, ManifestEntry, Track};
use minispot_importers::library::resolved_from_entry;
use minispot_importers::{
    download_to_library, resolve_url, track_id_for, ImportedTrack, ImporterConfig, ResolvedTrack,
};

use crate::app::App;

/// Source selector on the "Импорт библиотеки" tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySource {
    SpotifyCsv,
    SpotifyLink,
    YouTubeMusic,
    SoundCloud,
    Vk,
    Yandex,
    Manifest,
}

impl LibrarySource {
    pub const ALL: [LibrarySource; 7] = [
        LibrarySource::SpotifyCsv,
        LibrarySource::SpotifyLink,
        LibrarySource::YouTubeMusic,
        LibrarySource::SoundCloud,
        LibrarySource::Vk,
        LibrarySource::Yandex,
        LibrarySource::Manifest,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LibrarySource::SpotifyCsv => "Spotify CSV (Exportify)",
            LibrarySource::SpotifyLink => "Spotify (ссылка)",
            LibrarySource::YouTubeMusic => "YouTube Music",
            LibrarySource::SoundCloud => "SoundCloud",
            LibrarySource::Vk => "ВКонтакте",
            LibrarySource::Yandex => "Яндекс.Музыка",
            LibrarySource::Manifest => "import_manifest.json",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            LibrarySource::SpotifyCsv => "Путь к CSV-файлу Exportify",
            LibrarySource::SpotifyLink => "https://open.spotify.com/playlist/…",
            LibrarySource::YouTubeMusic => "https://music.youtube.com/playlist?list=…",
            LibrarySource::SoundCloud => "https://soundcloud.com/user/sets/…",
            LibrarySource::Vk => "https://vk.com/music/playlist/…",
            LibrarySource::Yandex => "https://music.yandex.ru/album/… или /playlist/…",
            LibrarySource::Manifest => "Путь к import_manifest.json",
        }
    }

    pub fn is_file(self) -> bool {
        matches!(self, LibrarySource::SpotifyCsv | LibrarySource::Manifest)
    }

    pub fn is_spotify(self) -> bool {
        matches!(self, LibrarySource::SpotifyCsv | LibrarySource::SpotifyLink)
    }
}

/// State of one import job in the queue.
#[derive(Debug, Clone)]
pub enum JobStatus {
    Pending,
    Running(u8),
    Done,
    Skipped(String),
    Failed(String),
}

/// One track queued for download.
#[derive(Debug, Clone)]
pub struct ImportJob {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub resolved: ResolvedTrack,
    pub playlist: Option<String>,
    pub status: JobStatus,
}

/// Persistent UI state of the import screens.
pub struct ImportState {
    pub url_input: String,
    pub resolving: bool,
    pub resolve_error: Option<String>,
    pub resolved: Option<ResolvedTrack>,
    pub selected: Vec<bool>,
    pub jobs: Vec<ImportJob>,
    pub next_job_id: u64,
    pub batch_total: usize,
    pub batch_done: usize,
    pub queue_running: bool,

    // Library transfer tab.
    pub lib_source: LibrarySource,
    pub lib_input: String,
    pub lib_playlist: String,
    pub lib_resolving: bool,
    pub lib_error: Option<String>,
    pub lib_preview: Vec<ManifestEntry>,
    pub lib_selected: Vec<bool>,
    pub lib_preview_title: String,
}

impl Default for ImportState {
    fn default() -> Self {
        Self {
            url_input: String::new(),
            resolving: false,
            resolve_error: None,
            resolved: None,
            selected: Vec::new(),
            jobs: Vec::new(),
            next_job_id: 1,
            batch_total: 0,
            batch_done: 0,
            queue_running: false,
            lib_source: LibrarySource::SpotifyCsv,
            lib_input: String::new(),
            lib_playlist: String::new(),
            lib_resolving: false,
            lib_error: None,
            lib_preview: Vec::new(),
            lib_selected: Vec::new(),
            lib_preview_title: String::new(),
        }
    }
}

/// Messages sent from background import threads to the UI.
#[derive(Debug)]
pub enum ImportEvent {
    UrlResolved(Result<ResolvedTrack, String>),
    LibraryPreview(Result<LibraryPreview, String>),
    JobProgress {
        job_id: u64,
        percent: u8,
    },
    JobFinished {
        job_id: u64,
        result: Result<ImportedTrack, String>,
    },
    QueueFinished,
}

/// Result of resolving a library-transfer source.
#[derive(Debug)]
pub struct LibraryPreview {
    pub title: String,
    pub entries: Vec<ManifestEntry>,
}

/// Unique, deterministic track id for a resolved track.
pub fn id_for_resolved(track: &ResolvedTrack) -> String {
    track_id_for(&format!("{}|{}", track.source_url, track.title))
}

/// Spawn a thread that resolves a URL.
pub fn spawn_resolve_url(
    url: String,
    config: ImporterConfig,
    tx: Sender<ImportEvent>,
    ctx: eframe::egui::Context,
) {
    thread::spawn(move || {
        let result = resolve_url(&url, &config).map_err(|err| format!("{err:#}"));
        let _ = tx.send(ImportEvent::UrlResolved(result));
        ctx.request_repaint();
    });
}

fn resolve_input_path(input: &str, config_dir: &Path) -> PathBuf {
    let path = PathBuf::from(input.trim());
    if path.is_absolute() || path.exists() {
        path
    } else {
        config_dir.join(path)
    }
}

fn manifest_from_resolved(track: &ResolvedTrack, playlist: Option<String>) -> ManifestEntry {
    ManifestEntry {
        source: if track.source_url.is_empty() {
            track.source.clone()
        } else {
            track.source_url.clone()
        },
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration: track.duration,
        playlist,
    }
}

/// Resolve a library-transfer source into manifest entries.
pub fn preview_library(
    source: LibrarySource,
    input: &str,
    playlist_override: &str,
    config: &ImporterConfig,
    config_dir: &Path,
) -> Result<LibraryPreview, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(match source {
            LibrarySource::SpotifyCsv => "Укажите путь к CSV-файлу Exportify".to_string(),
            LibrarySource::Manifest => "Укажите путь к import_manifest.json".to_string(),
            _ => "Вставьте ссылку на плейлист или альбом".to_string(),
        });
    }
    let override_name = {
        let trimmed = playlist_override.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    if source.is_file() {
        let path = resolve_input_path(input, config_dir);
        let mut entries = load_any_manifest(&path, None).map_err(|err| format!("{err}"))?;
        if let Some(name) = &override_name {
            for entry in &mut entries {
                entry.playlist = Some(name.clone());
            }
        } else if source == LibrarySource::SpotifyCsv {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Spotify")
                .to_string();
            for entry in &mut entries {
                if entry.playlist_name().is_none() {
                    entry.playlist = Some(stem.clone());
                }
            }
        }
        let title = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(input)
            .to_string();
        return Ok(LibraryPreview { title, entries });
    }

    let resolved = resolve_url(input, config).map_err(|err| format!("{err:#}"))?;
    let mut entries = Vec::new();
    let mut title = resolved.title.clone();
    if resolved.is_collection() {
        let playlist = override_name.unwrap_or_else(|| resolved.title.clone());
        for entry in &resolved.entries {
            entries.push(manifest_from_resolved(entry, Some(playlist.clone())));
        }
    } else {
        if title.is_empty() {
            title = resolved.display_artist().to_string();
        }
        entries.push(manifest_from_resolved(&resolved, override_name));
    }
    Ok(LibraryPreview { title, entries })
}

/// Spawn a thread that resolves a library-transfer source.
pub fn spawn_library_preview(
    source: LibrarySource,
    input: String,
    playlist: String,
    config: ImporterConfig,
    config_dir: PathBuf,
    tx: Sender<ImportEvent>,
    ctx: eframe::egui::Context,
) {
    thread::spawn(move || {
        let result = preview_library(source, &input, &playlist, &config, &config_dir);
        let _ = tx.send(ImportEvent::LibraryPreview(result));
        ctx.request_repaint();
    });
}

/// Build an import job from a resolved leaf track.
pub fn job_from_resolved(
    app: &mut App,
    resolved: ResolvedTrack,
    playlist: Option<String>,
) -> ImportJob {
    let id = app.import.next_job_id;
    app.import.next_job_id += 1;
    ImportJob {
        id,
        title: resolved.title.clone(),
        artist: resolved.display_artist().to_string(),
        resolved,
        playlist,
        status: JobStatus::Pending,
    }
}

/// Find an already imported track that duplicates `source_url`/`content_hash`.
///
/// A track only counts as a duplicate when its audio file is actually present
/// in the library: stale index entries whose file was deleted must never block
/// re-downloading, otherwise the newly downloaded file gets thrown away and the
/// library keeps pointing at a missing file.
///
/// `exclude_id` skips the track that the current download is replacing (track
/// ids are deterministic, so re-downloading a track overwrites its own file).
fn find_existing_duplicate(
    library_root: &Path,
    tracks: &[Track],
    source_url: &str,
    content_hash: Option<&str>,
    exclude_id: Option<&str>,
) -> Option<(String, String)> {
    tracks
        .iter()
        .filter(|t| exclude_id != Some(t.id.as_str()))
        .filter(|t| library_root.join(&t.path).is_file())
        .find(|t| {
            (content_hash.is_some() && t.content_hash.as_deref() == content_hash)
                || (!source_url.trim().is_empty() && t.source_url.as_deref() == Some(source_url))
        })
        .map(|t| (t.id.clone(), t.display_title().to_string()))
}

impl App {
    /// Queue selected leaves of a resolved link and start downloading.
    pub fn enqueue_resolved(
        &mut self,
        resolved: &ResolvedTrack,
        selected: &[bool],
        playlist: Option<String>,
    ) {
        let leaves: Vec<ResolvedTrack> = if resolved.is_collection() {
            resolved.entries.clone()
        } else {
            vec![resolved.clone()]
        };
        let mut added = 0usize;
        for (index, leaf) in leaves.into_iter().enumerate() {
            if !selected.get(index).copied().unwrap_or(true) {
                continue;
            }
            let playlist_name = playlist.clone().or_else(|| {
                if resolved.is_collection() {
                    let title = resolved.title.trim();
                    (!title.is_empty()).then(|| title.to_string())
                } else {
                    None
                }
            });
            let mut job = job_from_resolved(self, leaf, playlist_name);
            // Pre-download dedup by source URL (only if the file is still there).
            let candidate_id = id_for_resolved(&job.resolved);
            if let Some(existing) = find_existing_duplicate(
                self.library.root(),
                self.library.tracks(),
                &job.resolved.source_url,
                None,
                Some(&candidate_id),
            ) {
                let (existing_id, existing_title) = existing;
                if let Some(name) = job.playlist.clone() {
                    self.add_track_to_named_playlist(&name, &existing_id);
                }
                job.status = JobStatus::Skipped(format!("уже в библиотеке: {existing_title}"));
            }
            self.import.jobs.push(job);
            added += 1;
        }
        if added > 0 {
            self.start_import_queue();
        }
    }

    /// Queue selected manifest entries (library transfer).
    pub fn enqueue_manifest(&mut self, entries: &[ManifestEntry], selected: &[bool]) {
        let mut added = 0usize;
        for (index, entry) in entries.iter().enumerate() {
            if !selected.get(index).copied().unwrap_or(true) {
                continue;
            }
            if !entry.is_valid() {
                continue;
            }
            let resolved = resolved_from_entry(entry);
            let playlist = entry.playlist_name().map(str::to_string);
            let mut job = job_from_resolved(self, resolved, playlist);
            let candidate_id = id_for_resolved(&job.resolved);
            if let Some(existing) = find_existing_duplicate(
                self.library.root(),
                self.library.tracks(),
                &job.resolved.source_url,
                None,
                Some(&candidate_id),
            ) {
                let (existing_id, existing_title) = existing;
                if let Some(name) = job.playlist.clone() {
                    self.add_track_to_named_playlist(&name, &existing_id);
                }
                job.status = JobStatus::Skipped(format!("уже в библиотеке: {existing_title}"));
            }
            self.import.jobs.push(job);
            added += 1;
        }
        if added > 0 {
            self.start_import_queue();
        }
    }

    /// Start the background worker for all pending jobs (if not already running).
    pub fn start_import_queue(&mut self) {
        if self.import.queue_running {
            return;
        }
        let pending: Vec<(u64, ResolvedTrack, String)> = self
            .import
            .jobs
            .iter()
            .filter(|job| matches!(job.status, JobStatus::Pending))
            .map(|job| (job.id, job.resolved.clone(), id_for_resolved(&job.resolved)))
            .collect();
        if pending.is_empty() {
            return;
        }
        self.import.queue_running = true;
        self.import.batch_total = pending.len();
        self.import.batch_done = 0;
        let config = ImporterConfig::from_import_config(&self.config.import);
        let library_dir = self.library.root().to_path_buf();
        let tx = self.import_tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            for (job_id, resolved, id) in pending {
                let mut last_sent = 255u8;
                let result =
                    download_to_library(&config, &resolved, &library_dir, &id, &mut |percent| {
                        if percent == 100 || last_sent == 255 || percent.abs_diff(last_sent) >= 5 {
                            last_sent = percent;
                            let _ = tx.send(ImportEvent::JobProgress { job_id, percent });
                            ctx.request_repaint();
                        }
                    });
                let _ = tx.send(ImportEvent::JobFinished {
                    job_id,
                    result: result.map_err(|err| format!("{err:#}")),
                });
                ctx.request_repaint();
            }
            let _ = tx.send(ImportEvent::QueueFinished);
            ctx.request_repaint();
        });
    }

    /// Find or create a playlist by name and add a track id to it.
    pub fn add_track_to_named_playlist(&mut self, name: &str, track_id: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let playlist_id = match self.user.playlists.iter().find(|p| p.name == name) {
            Some(existing) => existing.id.clone(),
            None => {
                let base = format!("pl_import_{}", &track_id_for(name)[4..]);
                let mut id = base.clone();
                let mut suffix = 1;
                while self.user.playlist(&id).is_some() {
                    id = format!("{base}_{suffix}");
                    suffix += 1;
                }
                if let Err(err) = self.user.create_playlist(id.clone(), name, unix_now()) {
                    warn!("не удалось создать плейлист «{name}»: {err}");
                    return;
                }
                id
            }
        };
        if let Ok(true) = self.user.add_to_playlist(&playlist_id, track_id) {
            self.dirty = true;
        }
    }

    /// Process all pending background import events (called once per frame).
    pub fn poll_import_events(&mut self) {
        let events: Vec<ImportEvent> = self.import_rx.try_iter().collect();
        for event in events {
            self.handle_import_event(event);
        }
    }

    fn handle_import_event(&mut self, event: ImportEvent) {
        match event {
            ImportEvent::UrlResolved(result) => {
                self.import.resolving = false;
                match result {
                    Ok(resolved) => {
                        let count = resolved.leaf_count();
                        self.import.selected = vec![true; count];
                        self.import.resolved = Some(resolved);
                        self.import.resolve_error = None;
                    }
                    Err(err) => {
                        self.import.resolved = None;
                        self.import.resolve_error = Some(err);
                    }
                }
            }
            ImportEvent::LibraryPreview(result) => {
                self.import.lib_resolving = false;
                match result {
                    Ok(preview) => {
                        let count = preview.entries.len();
                        self.import.lib_preview = preview.entries;
                        self.import.lib_selected = vec![true; count];
                        self.import.lib_preview_title = preview.title;
                        self.import.lib_error = None;
                    }
                    Err(err) => {
                        self.import.lib_preview.clear();
                        self.import.lib_selected.clear();
                        self.import.lib_error = Some(err);
                    }
                }
            }
            ImportEvent::JobProgress { job_id, percent } => {
                if let Some(job) = self.import.jobs.iter_mut().find(|j| j.id == job_id) {
                    job.status = JobStatus::Running(percent);
                }
            }
            ImportEvent::JobFinished { job_id, result } => {
                self.import.batch_done += 1;
                let Some(index) = self.import.jobs.iter().position(|j| j.id == job_id) else {
                    return;
                };
                let playlist = self.import.jobs[index].playlist.clone();
                match result {
                    Ok(imported) => {
                        // Dedup by content hash or source URL against the library.
                        // Only real, present files count: a stale entry with a
                        // missing file must not cause the fresh download to be
                        // deleted, and a re-download replacing the same track id
                        // is not a duplicate at all (ids are deterministic, so
                        // both paths point to the very same file).
                        let duplicate = find_existing_duplicate(
                            self.library.root(),
                            self.library.tracks(),
                            imported.track.source_url.as_deref().unwrap_or(""),
                            imported.track.content_hash.as_deref(),
                            Some(&imported.track.id),
                        );
                        if let Some((existing_id, existing_title)) = duplicate {
                            let existing_path = self
                                .library
                                .track(&existing_id)
                                .map(|t| self.library.root().join(&t.path));
                            let same_file = existing_path
                                .as_deref()
                                .is_some_and(|path| path == imported.audio_path.as_path())
                                || existing_path
                                    .as_deref()
                                    .and_then(|p| std::fs::canonicalize(p).ok())
                                    .zip(std::fs::canonicalize(&imported.audio_path).ok())
                                    .is_some_and(|(a, b)| a == b);
                            if !same_file {
                                let _ = std::fs::remove_file(&imported.audio_path);
                            }
                            if let Some(name) = playlist.as_deref() {
                                self.add_track_to_named_playlist(name, &existing_id);
                                self.invalidate_view_cache();
                            }
                            self.import.jobs[index].status =
                                JobStatus::Skipped(format!("уже в библиотеке: {existing_title}"));
                        } else {
                            let track: Track = imported.track;
                            let track_id = track.id.clone();
                            let label =
                                format!("{} — {}", track.display_artist(), track.display_title());
                            self.library.index_mut().upsert(track);
                            if let Err(err) = self
                                .library
                                .index()
                                .save(&self.library.root().join("index.json"))
                            {
                                warn!("не удалось сохранить index.json: {err}");
                            }
                            if let Some(name) = playlist.as_deref() {
                                self.add_track_to_named_playlist(name, &track_id);
                            }
                            self.invalidate_view_cache();
                            self.import.jobs[index].status = JobStatus::Done;
                            info!("импортирован трек: {label}");
                            self.dirty = true;
                            self.persist();
                        }
                    }
                    Err(err) => {
                        self.import.jobs[index].status = JobStatus::Failed(err);
                    }
                }
            }
            ImportEvent::QueueFinished => {
                self.import.queue_running = false;
                // Pick up jobs queued while the worker was running.
                if self
                    .import
                    .jobs
                    .iter()
                    .any(|job| matches!(job.status, JobStatus::Pending))
                {
                    self.start_import_queue();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, path: &str, url: &str, hash: Option<&str>) -> Track {
        Track {
            id: id.to_string(),
            title: id.to_string(),
            artist: "A".to_string(),
            album: None,
            duration: 1,
            path: path.to_string(),
            cover_path: None,
            added_at: 0,
            tg_msg_id: 0,
            source: Some("youtube".to_string()),
            source_url: Some(url.to_string()),
            content_hash: hash.map(str::to_string),
            cached_path: None,
            stream_headers: None,
        }
    }

    #[test]
    fn stale_entry_with_missing_file_does_not_block_redownload() {
        let dir = std::env::temp_dir().join(format!("minispot-dedup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let stale = track(
            "imp_old",
            "audio/imp_old.m4a",
            "https://youtu.be/x",
            Some("h1"),
        );
        assert!(find_existing_duplicate(
            &dir,
            std::slice::from_ref(&stale),
            "https://youtu.be/x",
            Some("h1"),
            None
        )
        .is_none());

        std::fs::create_dir_all(dir.join("audio")).expect("mkdir");
        std::fs::write(dir.join("audio/imp_old.m4a"), b"x").expect("write");
        assert!(find_existing_duplicate(
            &dir,
            std::slice::from_ref(&stale),
            "https://youtu.be/x",
            Some("h1"),
            None
        )
        .is_some());
        // Re-downloading the same track id replaces its own file: not a duplicate.
        assert!(find_existing_duplicate(
            &dir,
            std::slice::from_ref(&stale),
            "https://youtu.be/x",
            Some("h1"),
            Some("imp_old")
        )
        .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
