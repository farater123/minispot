//! Background AI jobs (categorisation and search) and their UI state.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;

use eframe::egui::Context;
use minispot_core::{
    build_local_shelves, hour_of_day, rank_external_candidates, shelves_to_cache, taste_profile,
    unix_now, AiCache, AiClient, AiConfig, AiError, Candidate, CandidateSource, CategoriesStore,
    Index, RecCandidate, RecsCache, Shelf, Track, UserData,
};
use minispot_importers::{
    search_youtube, search_youtube_detailed, update_yt_dlp, yt_dlp_version, ImporterConfig,
    ResolvedTrack,
};

use crate::app::App;

/// Error surfaced to the UI, with a flag for the "balance is empty" case.
#[derive(Debug, Clone)]
pub struct AiFailure {
    pub message: String,
    pub is_balance: bool,
    pub key_status: Option<String>,
}

impl AiFailure {
    pub fn from_error(err: &AiError) -> Self {
        Self {
            message: err.to_string(),
            is_balance: err.is_balance(),
            key_status: err.key_status().map(str::to_string),
        }
    }
}

/// Result of one categorisation run.
#[derive(Debug, Clone)]
pub struct CategorizeReport {
    pub total: usize,
    /// Number of tracks that received at least one category.
    pub categorized: usize,
}

/// Result of an internet AI search: the LLM proposes YouTube queries and
/// yt-dlp fetches real candidates; the local library is not involved.
#[derive(Debug, Clone)]
pub struct SearchOutcome {
    pub query: String,
    /// Search queries actually used (original first, then LLM suggestions).
    pub queries: Vec<String>,
    pub candidates: Vec<Candidate>,
    pub note: Option<String>,
    pub ai_failure: Option<AiFailure>,
}

/// Result of an online recommendations update.
#[derive(Debug)]
pub struct RecsOutcome {
    /// External shelves with cached candidates.
    pub shelves: Vec<Shelf>,
    pub error: Option<String>,
    pub cancelled: bool,
}

/// Messages from AI worker threads.
#[derive(Debug)]
pub enum AiEvent {
    Categorized(Result<CategorizeReport, AiFailure>),
    Searched(Result<SearchOutcome, AiFailure>),
    WebSearched(Result<(String, Vec<Candidate>), String>),
    ConnectionChecked(Result<String, AiFailure>),
    RecsProgress {
        done: usize,
        total: usize,
        title: String,
    },
    RecsDone(RecsOutcome),
    YtSearched(Result<(String, Vec<Candidate>), String>),
    YtVersion(Result<String, String>),
    YtUpdated(Result<String, String>),
    YtDownloaded(Result<String, String>),
}

/// UI state of the "Категории" and "ИИ-поиск" screens.
#[derive(Default)]
pub struct AiState {
    pub busy: bool,
    pub progress: Option<(usize, usize)>,
    pub status: Option<String>,
    pub error: Option<String>,
    pub balance_error: Option<String>,
    pub selected_group: Option<String>,
    pub auto_playlists: bool,
    pub checking: bool,
    pub check_result: Option<Result<String, String>>,

    // AI search screen.
    pub search_query: String,
    pub searching: bool,
    pub search_results: Vec<Candidate>,
    pub search_done: bool,
    pub search_error: Option<String>,
    pub search_note: Option<String>,
    pub refine_query: String,
    pub show_refine: bool,
    pub web_query: String,
    pub web_pool: Vec<Candidate>,
    pub web_shown: usize,
    pub web_loading: bool,
    pub web_error: Option<String>,

    // Recommendations screen.
    pub recs_shelves: Vec<Shelf>,
    pub recs_loading: bool,
    pub recs_progress: (usize, usize),
    pub recs_progress_title: String,
    pub recs_cancel: Option<Arc<AtomicBool>>,
    pub recs_error: Option<String>,
    pub recs_offline: bool,
    pub recs_offline_note: Option<String>,
    pub recs_generated_at: i64,
    pub recs_initialized: bool,

    // "Искать в YouTube" screen and yt-dlp status.
    pub yt_query: String,
    pub yt_results: Vec<Candidate>,
    pub yt_loading: bool,
    pub yt_error: Option<String>,
    pub yt_note: Option<String>,
    pub yt_version: Option<Result<String, String>>,
    pub yt_checking: bool,
    pub yt_updating: bool,
    pub yt_update_result: Option<Result<String, String>>,
    pub yt_downloading: bool,
    pub yt_download_result: Option<Result<String, String>>,
}

/// Spawn categorisation of the whole library in a background thread.
pub fn spawn_categorize(
    tracks: Vec<Track>,
    config: AiConfig,
    cache_path: PathBuf,
    categories_path: PathBuf,
    mut store: CategoriesStore,
    tx: Sender<AiEvent>,
    ctx: Context,
) {
    thread::spawn(move || {
        let result = (|| -> Result<CategorizeReport, AiFailure> {
            let mut client =
                AiClient::new(&config, &cache_path).map_err(|err| AiFailure::from_error(&err))?;
            let categories = client
                .categorize_tracks(&tracks)
                .map_err(|err| AiFailure::from_error(&err))?;
            let now = unix_now();
            let mut categorized = 0usize;
            for category in &categories {
                if !category.categories.is_empty() {
                    categorized += 1;
                }
                store.set(&category.track_id, category.categories.clone(), now);
            }
            if let Err(err) = store.save(&categories_path) {
                return Err(AiFailure {
                    message: format!("не удалось сохранить categories.json: {err}"),
                    is_balance: false,
                    key_status: None,
                });
            }
            Ok(CategorizeReport {
                total: tracks.len(),
                categorized,
            })
        })();
        let _ = tx.send(AiEvent::Categorized(result));
        ctx.request_repaint();
    });
}

/// Spawn an internet AI search: the LLM (when available) expands the request
/// into concrete YouTube queries, then yt-dlp searches YouTube directly.
/// Nothing is read from the local library and no history is sent anywhere.
pub fn spawn_ai_search(
    query: String,
    config: AiConfig,
    cache_path: PathBuf,
    importer: ImporterConfig,
    tx: Sender<AiEvent>,
    ctx: Context,
) {
    thread::spawn(move || {
        let result = (|| -> Result<SearchOutcome, AiFailure> {
            let mut queries: Vec<String> = vec![query.clone()];
            let note: Option<String>;
            let mut ai_failure: Option<AiFailure> = None;
            match AiClient::new(&config, &cache_path) {
                Ok(mut client) => {
                    if client.has_key() {
                        match client.suggest_queries(&query) {
                            Ok(suggested) => {
                                for item in suggested {
                                    if !queries.iter().any(|q| q == &item) {
                                        queries.push(item);
                                    }
                                }
                                note = Some(format!(
                                    "ИИ предложил запросы: {}",
                                    queries
                                        .iter()
                                        .skip(1)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join("; ")
                                ));
                            }
                            Err(err) => {
                                let failure = AiFailure::from_error(&err);
                                note = Some(format!(
                                    "ИИ недоступен ({}), показан обычный поиск YouTube",
                                    failure.message
                                ));
                                ai_failure = Some(failure);
                            }
                        }
                    } else {
                        note = Some(
                            "ИИ-ключ не задан — выполнен обычный поиск YouTube через yt-dlp"
                                .to_string(),
                        );
                    }
                }
                Err(err) => {
                    let failure = AiFailure::from_error(&err);
                    note = Some(format!(
                        "ИИ недоступен ({}), показан обычный поиск YouTube",
                        failure.message
                    ));
                    ai_failure = Some(failure);
                }
            }

            let mut candidates: Vec<Candidate> = Vec::new();
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut last_error: Option<String> = None;
            for search_query in &queries {
                match search_youtube(search_query, 6, &importer) {
                    Ok(tracks) => {
                        for track in tracks {
                            let key = track.source_url.trim().to_lowercase();
                            if !key.is_empty() && !seen.insert(key) {
                                continue;
                            }
                            candidates.push(Candidate {
                                track_id: None,
                                title: track.title.clone(),
                                artist: track.display_artist().to_string(),
                                album: None,
                                duration: track.duration,
                                source: CandidateSource::Youtube,
                                url: Some(track.source_url.clone()),
                                query: Some(search_query.clone()),
                                score: 50.0,
                            });
                        }
                    }
                    Err(err) => last_error = Some(format!("{err:#}")),
                }
                if candidates.len() >= 15 {
                    break;
                }
            }
            if candidates.is_empty() {
                let message = last_error.unwrap_or_else(|| {
                    "Ничего не найдено на YouTube — уточните запрос".to_string()
                });
                return Err(AiFailure {
                    message,
                    is_balance: false,
                    key_status: None,
                });
            }
            Ok(SearchOutcome {
                query,
                queries,
                candidates,
                note,
                ai_failure,
            })
        })();
        let _ = tx.send(AiEvent::Searched(result));
        ctx.request_repaint();
    });
}

fn youtube_candidates(tracks: Vec<ResolvedTrack>, query: &str) -> Vec<Candidate> {
    tracks
        .into_iter()
        .map(|track| Candidate {
            track_id: None,
            title: track.title.clone(),
            artist: track.display_artist().to_string(),
            album: None,
            duration: track.duration,
            source: CandidateSource::Youtube,
            url: Some(track.source_url.clone()),
            query: Some(query.to_string()),
            score: 50.0,
        })
        .collect()
}

/// Spawn a direct YouTube search via yt-dlp (the "Искать в YouTube" screen).
pub fn spawn_yt_search(query: String, importer: ImporterConfig, tx: Sender<AiEvent>, ctx: Context) {
    thread::spawn(move || {
        let result = search_youtube(&query, 12, &importer)
            .map(|tracks| (query.clone(), youtube_candidates(tracks, &query)))
            .map_err(|err| format!("{err:#}"));
        let _ = tx.send(AiEvent::YtSearched(result));
        ctx.request_repaint();
    });
}

/// Spawn `yt-dlp --version`.
pub fn spawn_yt_version(importer: ImporterConfig, tx: Sender<AiEvent>, ctx: Context) {
    thread::spawn(move || {
        let result = yt_dlp_version(&importer);
        let _ = tx.send(AiEvent::YtVersion(result));
        ctx.request_repaint();
    });
}

/// Download a standalone yt-dlp binary into `<data_dir>/bin/` on explicit
/// user request (release builds never bundle yt-dlp). Returns the saved path.
pub fn spawn_download_ytdlp(data_dir: PathBuf, tx: Sender<AiEvent>, ctx: Context) {
    thread::spawn(move || {
        let result = (|| -> Result<String, String> {
            let (asset, file_name) = if cfg!(target_os = "windows") {
                ("yt-dlp.exe", "yt-dlp.exe")
            } else if cfg!(target_os = "macos") {
                ("yt-dlp_macos", "yt-dlp")
            } else {
                ("yt-dlp_linux", "yt-dlp")
            };
            let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
            let bin_dir = data_dir.join("bin");
            std::fs::create_dir_all(&bin_dir)
                .map_err(|err| format!("не удалось создать {}: {err}", bin_dir.display()))?;
            let target = bin_dir.join(file_name);
            let tmp = bin_dir.join(format!("{file_name}.download"));
            let client = minispot_core::http::blocking_client(std::time::Duration::from_secs(300))?;
            let mut response = client
                .get(&url)
                .send()
                .map_err(|err| format!("не удалось скачать yt-dlp: {err}"))?;
            if !response.status().is_success() {
                return Err(format!(
                    "GitHub вернул HTTP {} при скачивании yt-dlp",
                    response.status().as_u16()
                ));
            }
            let mut file = std::fs::File::create(&tmp)
                .map_err(|err| format!("не удалось создать {}: {err}", tmp.display()))?;
            let copied = std::io::copy(&mut response, &mut file)
                .map_err(|err| format!("ошибка загрузки yt-dlp: {err}"))?;
            drop(file);
            if copied < 512 * 1024 {
                let _ = std::fs::remove_file(&tmp);
                return Err("скачанный файл yt-dlp подозрительно мал — повторите попытку".into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
            }
            if target.exists() {
                let _ = std::fs::remove_file(&target);
            }
            std::fs::rename(&tmp, &target).map_err(|err| {
                let _ = std::fs::remove_file(&tmp);
                format!("не удалось сохранить {}: {err}", target.display())
            })?;
            // YouTube needs a JavaScript runtime to solve nsig; without it
            // yt-dlp falls back to clients whose URLs often return HTTP 403.
            // Download Deno next to yt-dlp (best-effort: yt-dlp still works
            // for many videos without it).
            let deno_note = match download_deno(&bin_dir) {
                Ok(()) => String::new(),
                Err(err) => format!(" (Deno не загружен: {err})"),
            };
            Ok(format!("{}{deno_note}", target.display()))
        })();
        let _ = tx.send(AiEvent::YtDownloaded(result));
        ctx.request_repaint();
    });
}

/// Download the official Deno binary (JavaScript runtime for yt-dlp) into
/// `bin_dir`. Only called from the explicit "Download yt-dlp" button.
fn download_deno(bin_dir: &std::path::Path) -> Result<(), String> {
    let target_name = if cfg!(target_os = "windows") {
        "deno.exe"
    } else {
        "deno"
    };
    let target = bin_dir.join(target_name);
    if target.is_file() {
        return Ok(());
    }
    let asset = if cfg!(target_os = "windows") {
        "deno-x86_64-pc-windows-msvc.zip"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "deno-aarch64-apple-darwin.zip"
        } else {
            "deno-x86_64-apple-darwin.zip"
        }
    } else if cfg!(target_arch = "aarch64") {
        "deno-aarch64-unknown-linux-gnu.zip"
    } else {
        "deno-x86_64-unknown-linux-gnu.zip"
    };
    let url = format!("https://github.com/denoland/deno/releases/latest/download/{asset}");
    let client = minispot_core::http::blocking_client(std::time::Duration::from_secs(300))?;
    let mut response = client
        .get(&url)
        .send()
        .map_err(|err| format!("не удалось скачать Deno: {err}"))?;
    if !response.status().is_success() {
        return Err(format!("GitHub вернул HTTP {}", response.status().as_u16()));
    }
    let tmp_zip = bin_dir.join("deno.download.zip");
    let mut file = std::fs::File::create(&tmp_zip)
        .map_err(|err| format!("не удалось создать {}: {err}", tmp_zip.display()))?;
    std::io::copy(&mut response, &mut file)
        .map_err(|err| format!("ошибка загрузки Deno: {err}"))?;
    drop(file);
    let archive = std::fs::File::open(&tmp_zip)
        .map_err(|err| format!("не удалось открыть архив Deno: {err}"))?;
    let mut zip =
        zip::ZipArchive::new(archive).map_err(|err| format!("архив Deno повреждён: {err}"))?;
    let mut extracted = None;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|err| format!("ошибка чтения архива Deno: {err}"))?;
        let name = entry.name().to_string();
        let base = name.rsplit('/').next().unwrap_or(&name);
        if base == target_name {
            let tmp_bin = bin_dir.join(format!("{target_name}.download"));
            let mut out = std::fs::File::create(&tmp_bin)
                .map_err(|err| format!("не удалось создать {}: {err}", tmp_bin.display()))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|err| format!("ошибка распаковки Deno: {err}"))?;
            drop(out);
            extracted = Some(tmp_bin);
            break;
        }
    }
    let _ = std::fs::remove_file(&tmp_zip);
    let tmp_bin = extracted.ok_or_else(|| "в архиве Deno не найден бинарник".to_string())?;
    let size = std::fs::metadata(&tmp_bin).map(|m| m.len()).unwrap_or(0);
    if size < 10 * 1024 * 1024 {
        let _ = std::fs::remove_file(&tmp_bin);
        return Err("скачанный файл Deno подозрительно мал".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_bin, std::fs::Permissions::from_mode(0o755));
    }
    if target.exists() {
        let _ = std::fs::remove_file(&target);
    }
    std::fs::rename(&tmp_bin, &target).map_err(|err| {
        let _ = std::fs::remove_file(&tmp_bin);
        format!("не удалось сохранить {}: {err}", target.display())
    })?;
    Ok(())
}

/// Spawn `yt-dlp -U`.
pub fn spawn_yt_update(importer: ImporterConfig, tx: Sender<AiEvent>, ctx: Context) {
    thread::spawn(move || {
        let result = update_yt_dlp(&importer);
        let _ = tx.send(AiEvent::YtUpdated(result));
        ctx.request_repaint();
    });
}

/// Spawn an online recommendations update: for every external shelf plan,
/// search YouTube with yt-dlp (at most 5 queries, sequential -> never more
/// than one yt-dlp process from this worker), filter/rank locally and return
/// shelves with cached candidates. Only anonymous artist/genre/title queries
/// leave the machine; history and likes are never sent.
#[allow(clippy::too_many_arguments)]
pub fn spawn_recs_online(
    plan: Vec<Shelf>,
    library: Index,
    user: UserData,
    categories: CategoriesStore,
    importer: ImporterConfig,
    cancel: Arc<AtomicBool>,
    tx: Sender<AiEvent>,
    ctx: Context,
) {
    thread::spawn(move || {
        let now = unix_now();
        let profile = taste_profile(&library, &user, &categories, now);
        let total: usize = plan.iter().map(|shelf| shelf.queries.len()).sum();
        let mut done = 0usize;
        let mut shelves: Vec<Shelf> = Vec::new();
        let mut error: Option<String> = None;
        let mut cancelled = false;
        // Keep the online update compact: at most 20 candidates in total.
        const MAX_TOTAL_CANDIDATES: usize = 20;
        let mut total_candidates = 0usize;

        'outer: for shelf in plan {
            let mut result_shelf = Shelf {
                title: shelf.title.clone(),
                track_ids: Vec::new(),
                external: true,
                queries: shelf.queries.clone(),
                candidates: Vec::new(),
            };
            for query in &shelf.queries {
                if cancel.load(Ordering::SeqCst) {
                    cancelled = true;
                    break 'outer;
                }
                let _ = tx.send(AiEvent::RecsProgress {
                    done,
                    total,
                    title: query.clone(),
                });
                ctx.request_repaint();
                match search_youtube_detailed(query, 10, &importer) {
                    Ok(results) => {
                        let raw: Vec<RecCandidate> = results
                            .into_iter()
                            .map(|(track, view_count)| RecCandidate {
                                title: track.title.clone(),
                                artist: track.display_artist().to_string(),
                                url: track.source_url.clone(),
                                duration: track.duration,
                                thumbnail_url: track.thumbnail_url.clone(),
                                view_count,
                                query: query.clone(),
                                score: 0.0,
                            })
                            .collect();
                        let ranked = rank_external_candidates(
                            raw, query, &library, &user, &profile, now, 10,
                        );
                        for candidate in ranked {
                            if result_shelf.candidates.len() >= 8
                                || total_candidates >= MAX_TOTAL_CANDIDATES
                            {
                                break;
                            }
                            let duplicate = result_shelf.candidates.iter().any(|existing| {
                                existing.url == candidate.url
                                    || (existing.title.eq_ignore_ascii_case(&candidate.title)
                                        && existing.artist.eq_ignore_ascii_case(&candidate.artist))
                            });
                            if !duplicate {
                                result_shelf.candidates.push(candidate);
                                total_candidates += 1;
                            }
                        }
                    }
                    Err(err) => {
                        error = Some(format!("{err:#}"));
                        break 'outer;
                    }
                }
                done += 1;
                let _ = tx.send(AiEvent::RecsProgress {
                    done,
                    total,
                    title: query.clone(),
                });
                ctx.request_repaint();
            }
            if !result_shelf.candidates.is_empty() {
                shelves.push(result_shelf);
            }
        }
        let _ = tx.send(AiEvent::RecsDone(RecsOutcome {
            shelves,
            error,
            cancelled,
        }));
        ctx.request_repaint();
    });
}

/// Spawn a connection check against the configured AI provider.
pub fn spawn_check_connection(
    config: AiConfig,
    cache_path: PathBuf,
    tx: Sender<AiEvent>,
    ctx: Context,
) {
    thread::spawn(move || {
        let needs_key = config.provider_needs_key();
        let result = (|| -> Result<String, AiFailure> {
            let mut client =
                AiClient::new(&config, &cache_path).map_err(|err| AiFailure::from_error(&err))?;
            client
                .check_connection(needs_key)
                .map_err(|err| AiFailure::from_error(&err))
        })();
        let _ = tx.send(AiEvent::ConnectionChecked(result));
        ctx.request_repaint();
    });
}

/// Spawn a yt-dlp YouTube search; candidates are shown 3 at a time.
pub fn spawn_web_search(
    query: String,
    importer: ImporterConfig,
    tx: Sender<AiEvent>,
    ctx: Context,
) {
    thread::spawn(move || {
        let result = search_youtube(&query, 9, &importer)
            .map(|tracks| {
                let candidates = tracks
                    .into_iter()
                    .map(|track| Candidate {
                        track_id: None,
                        title: track.title.clone(),
                        artist: track.display_artist().to_string(),
                        album: None,
                        duration: track.duration,
                        source: CandidateSource::Youtube,
                        url: Some(track.source_url.clone()),
                        query: Some(query.clone()),
                        score: 50.0,
                    })
                    .collect::<Vec<_>>();
                (query, candidates)
            })
            .map_err(|err| format!("{err:#}"));
        let _ = tx.send(AiEvent::WebSearched(result));
        ctx.request_repaint();
    });
}

/// Convert an online recommendation candidate into a resolved track ready
/// for the import queue.
pub fn resolved_from_rec_candidate(candidate: &RecCandidate) -> ResolvedTrack {
    let query = candidate.query.trim();
    ResolvedTrack {
        source: "youtube".into(),
        source_url: candidate.url.clone(),
        title: candidate.title.clone(),
        artist: candidate.artist.clone(),
        album: None,
        duration: candidate.duration,
        thumbnail_url: candidate.thumbnail_url.clone(),
        match_query: (!query.is_empty()).then(|| query.to_string()),
        entries: Vec::new(),
    }
}

/// Convert a YouTube candidate into a resolved track ready for the import queue.
pub fn resolved_from_candidate(candidate: &Candidate) -> ResolvedTrack {
    let url = candidate.url.clone().unwrap_or_default();
    let query = candidate
        .query
        .clone()
        .or_else(|| Some(format!("{} - {}", candidate.artist, candidate.title)))
        .unwrap_or_default();
    ResolvedTrack {
        source: "youtube".into(),
        source_url: url,
        title: candidate.title.clone(),
        artist: candidate.artist.clone(),
        album: candidate.album.clone(),
        duration: candidate.duration,
        thumbnail_url: None,
        match_query: (!query.trim().is_empty()).then_some(query),
        entries: Vec::new(),
    }
}

impl App {
    /// Search YouTube directly (internet) via yt-dlp for the "Искать в
    /// YouTube" screen. Does not touch the local library.
    pub fn start_yt_search(&mut self) {
        let query = self.ai.yt_query.trim().to_string();
        if query.is_empty() {
            self.notice("Введите запрос для поиска в YouTube", true);
            return;
        }
        if self.ai.yt_loading {
            return;
        }
        self.ai.yt_loading = true;
        self.ai.yt_error = None;
        self.ai.yt_note = None;
        self.ai.yt_results.clear();
        let importer = ImporterConfig::from_import_config(&self.config.import);
        spawn_yt_search(query, importer, self.ai_tx.clone(), self.ctx.clone());
    }

    /// Check the installed yt-dlp version.
    pub fn check_ytdlp_version(&mut self) {
        if self.ai.yt_checking {
            return;
        }
        self.ai.yt_checking = true;
        self.ai.yt_version = None;
        let importer = ImporterConfig::from_import_config(&self.config.import);
        spawn_yt_version(importer, self.ai_tx.clone(), self.ctx.clone());
    }

    /// Download yt-dlp into the user data folder on explicit user request.
    pub fn download_ytdlp(&mut self) {
        if self.ai.yt_downloading {
            return;
        }
        self.ai.yt_downloading = true;
        self.ai.yt_download_result = None;
        spawn_download_ytdlp(self.data_dir.clone(), self.ai_tx.clone(), self.ctx.clone());
    }

    /// Persist the path to a newly downloaded yt-dlp and refresh its status.
    pub fn set_ytdlp_path(&mut self, path: String) {
        self.config.import.yt_dlp = Some(path.clone());
        self.settings.yt_dlp = path;
        if let Err(err) = self.config.save(&self.config_path) {
            self.notice(err, true);
        }
        self.check_ytdlp_version();
    }

    /// Update yt-dlp (`yt-dlp -U`).
    pub fn update_ytdlp(&mut self) {
        if self.ai.yt_updating {
            return;
        }
        self.ai.yt_updating = true;
        self.ai.yt_update_result = None;
        let importer = ImporterConfig::from_import_config(&self.config.import);
        spawn_yt_update(importer, self.ai_tx.clone(), self.ctx.clone());
    }

    /// Build/refresh recommendation shelves (from the 6–12 h cache unless
    /// `force`) and kick off online YouTube candidates via yt-dlp.
    pub fn refresh_recommendations(&mut self, force: bool) {
        self.ai.recs_initialized = true;
        self.ai.recs_error = None;
        if !self.config.recommendations.enabled {
            self.cancel_recommendations();
            self.ai.recs_shelves.clear();
            self.ai.recs_loading = false;
            self.ai.recs_offline = false;
            return;
        }
        if self.ai.recs_loading {
            if !force {
                return;
            }
            self.cancel_recommendations();
        }
        let now = unix_now();
        let cache_path = self.library.root().join("cache").join("recs.json");
        let cache = RecsCache::load(&cache_path);
        if !force && cache.is_fresh(now, self.config.recommendations.refresh_hours) {
            self.ai.recs_shelves = cache.shelves;
            self.ai.recs_generated_at = cache.generated_at;
            self.ai.recs_offline = false;
            self.ai.recs_offline_note = None;
            self.ai.recs_loading = false;
            return;
        }

        let hour = hour_of_day(now);
        let mut local = build_local_shelves(
            self.library.index(),
            &self.user,
            &self.categories,
            now,
            hour,
        );
        let external_plan = if self.config.recommendations.external_enabled {
            minispot_core::build_external_shelves(
                self.library.index(),
                &self.user,
                &self.categories,
                self.current_id.as_deref(),
                now,
                hour,
            )
        } else {
            Vec::new()
        };

        // Keep stale cached external shelves as an offline fallback while the
        // new update is loading (or if the network/yt-dlp is unavailable).
        let cached_external: Vec<Shelf> = cache
            .shelves
            .iter()
            .filter(|shelf| shelf.external && !shelf.candidates.is_empty())
            .cloned()
            .collect();
        self.ai.recs_generated_at = cache.generated_at;
        self.ai.recs_offline = false;
        self.ai.recs_offline_note = None;

        if external_plan.is_empty() {
            // No profile signals or external candidates disabled.
            self.ai.recs_shelves = local.clone();
            let new_cache = shelves_to_cache(local, now);
            if let Err(err) = new_cache.save(&cache_path) {
                log::warn!("не удалось сохранить cache/recs.json: {err}");
            }
            return;
        }

        local.extend(cached_external);
        self.ai.recs_shelves = local;

        let total: usize = external_plan.iter().map(|s| s.queries.len()).sum();
        let cancel = Arc::new(AtomicBool::new(false));
        self.ai.recs_loading = true;
        self.ai.recs_progress = (0, total);
        self.ai.recs_progress_title = String::new();
        self.ai.recs_cancel = Some(Arc::clone(&cancel));
        let importer = ImporterConfig::from_import_config(&self.config.import);
        spawn_recs_online(
            external_plan,
            self.library.index().clone(),
            self.user.clone(),
            self.categories.clone(),
            importer,
            cancel,
            self.ai_tx.clone(),
            self.ctx.clone(),
        );
    }

    /// Cancel an in-flight online recommendations update.
    pub fn cancel_recommendations(&mut self) {
        if let Some(flag) = &self.ai.recs_cancel {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Drop the recommendations cache and rebuild shelves.
    pub fn reset_recommendations(&mut self) {
        self.cancel_recommendations();
        let cache_path = self.library.root().join("cache").join("recs.json");
        let _ = std::fs::remove_file(&cache_path);
        self.ai.recs_shelves.clear();
        self.ai.recs_loading = false;
        self.ai.recs_offline = false;
        self.ai.recs_initialized = false;
        self.refresh_recommendations(true);
        self.notice("Рекомендации пересобраны", false);
    }

    /// Check the AI provider/key currently typed in the settings draft.
    pub fn check_ai_connection(&mut self) {
        if self.ai.checking {
            return;
        }
        let mut config = self.config.ai.clone();
        config.provider = self.settings.ai_provider.trim().to_lowercase();
        config.base_url = self.settings.ai_base_url.trim().to_string();
        config.api_key = self.settings.ai_api_key.trim().to_string();
        config.api_key_env = self.settings.ai_api_key_env.trim().to_string();
        config.model = self.settings.ai_model.trim().to_string();
        self.ai.checking = true;
        self.ai.check_result = None;
        let cache_path = self.library.root().join("ai_cache.json");
        spawn_check_connection(config, cache_path, self.ai_tx.clone(), self.ctx.clone());
    }

    /// Start categorising the whole library in the background.
    pub fn start_categorize(&mut self) {
        if self.ai.busy {
            return;
        }
        if !self.config.ai.categorize_enabled {
            self.notice("ИИ-категоризация выключена в Настройках → ИИ", true);
            return;
        }
        let tracks: Vec<Track> = self.library.tracks().to_vec();
        if tracks.is_empty() {
            self.notice("Библиотека пуста — нечего категоризировать", true);
            return;
        }
        self.ai.busy = true;
        self.ai.error = None;
        self.ai.balance_error = None;
        self.ai.status = Some(format!("Категоризирую {} треков…", tracks.len()));
        let cache_path = self.library.root().join("ai_cache.json");
        spawn_categorize(
            tracks,
            self.config.ai.clone(),
            cache_path,
            self.categories_path.clone(),
            self.categories.clone(),
            self.ai_tx.clone(),
            self.ctx.clone(),
        );
    }

    /// Start an AI search for `query` (uses `self.ai.search_query` when empty).
    pub fn start_ai_search(&mut self) {
        let query = self.ai.search_query.trim().to_string();
        if query.is_empty() {
            self.notice("Введите запрос для ИИ-поиска", true);
            return;
        }
        if self.ai.searching {
            return;
        }
        if !self.config.ai.search_enabled {
            self.notice("ИИ-поиск выключен в Настройках → ИИ", true);
            return;
        }
        self.ai.searching = true;
        self.ai.search_done = false;
        self.ai.search_error = None;
        self.ai.search_note = None;
        self.ai.search_results.clear();
        self.ai.web_pool.clear();
        self.ai.web_shown = 0;
        self.ai.web_error = None;
        self.ai.web_loading = false;
        self.ai.web_query.clear();
        self.ai.refine_query = query.clone();
        self.ai.show_refine = false;
        let cache_path = self.library.root().join("ai_cache.json");
        let importer = ImporterConfig::from_import_config(&self.config.import);
        spawn_ai_search(
            query,
            self.config.ai.clone(),
            cache_path,
            importer,
            self.ai_tx.clone(),
            self.ctx.clone(),
        );
    }

    /// Run a yt-dlp search for the given query.
    pub fn start_web_search(&mut self, query: String) {
        let query = query.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.ai.web_loading = true;
        self.ai.web_error = None;
        self.ai.web_query = query.clone();
        let importer = ImporterConfig::from_import_config(&self.config.import);
        spawn_web_search(query, importer, self.ai_tx.clone(), self.ctx.clone());
    }

    /// Show the next 3 web candidates, or search again when the pool is empty.
    pub fn search_more(&mut self) {
        if self.ai.web_loading {
            return;
        }
        if self.ai.web_shown + 3 < self.ai.web_pool.len() {
            self.ai.web_shown += 3;
            return;
        }
        if self.ai.web_pool.is_empty() && self.ai.web_query.trim().is_empty() {
            let query = if !self.ai.refine_query.trim().is_empty() {
                self.ai.refine_query.trim().to_string()
            } else {
                self.ai.search_query.trim().to_string()
            };
            self.start_web_search(query);
            return;
        }
        self.notice(
            "Кандидаты закончились — уточните запрос в поле «Нет нужного трека»",
            false,
        );
    }

    /// Remember a balance/auth failure: mark the key profile, save the config
    /// and set the banner shown on the AI screens and in settings.
    pub fn record_ai_failure(&mut self, failure: &AiFailure) {
        if let Some(status) = failure.key_status.as_deref() {
            let key = self.config.ai.resolved_api_key();
            let mut changed = false;
            for profile in &mut self.config.ai.keys {
                if !key.is_empty() && profile.api_key.trim() == key {
                    profile.status = Some(status.to_string());
                    changed = true;
                }
            }
            self.settings.mark_key_status(status);
            if changed {
                if let Err(err) = self.config.save(&self.config_path) {
                    log::warn!("не удалось сохранить статус ключа: {err}");
                }
            }
        }
        if failure.is_balance {
            self.ai.balance_error = Some(failure.message.clone());
        }
    }

    /// Create or update playlists named after every category group.
    pub fn create_auto_playlists(&mut self) -> usize {
        let groups = self.categories.groups();
        let mut updated = 0usize;
        for group in groups {
            let ids: Vec<String> = group
                .track_ids
                .iter()
                .filter(|id| self.library.track(id).is_some())
                .cloned()
                .collect();
            if ids.is_empty() {
                continue;
            }
            let name = group.name.clone();
            let playlist_id = match self.user.playlists.iter().find(|p| p.name == name) {
                Some(existing) => existing.id.clone(),
                None => {
                    let base = format!("pl_cat_{}", &minispot_importers::track_id_for(&name)[4..]);
                    let mut id = base.clone();
                    let mut suffix = 1;
                    while self.user.playlist(&id).is_some() {
                        id = format!("{base}_{suffix}");
                        suffix += 1;
                    }
                    if let Err(err) = self.user.create_playlist(id.clone(), &name, unix_now()) {
                        log::warn!("не удалось создать плейлист «{name}»: {err}");
                        continue;
                    }
                    id
                }
            };
            if let Some(playlist) = self.user.playlist_mut(&playlist_id) {
                if playlist.tracks != ids {
                    playlist.tracks = ids;
                    self.dirty = true;
                    updated += 1;
                }
            }
        }
        updated
    }

    /// Process background AI events (called once per frame).
    pub fn poll_ai_events(&mut self) {
        let events: Vec<AiEvent> = self.ai_rx.try_iter().collect();
        for event in events {
            self.handle_ai_event(event);
        }
    }

    fn handle_ai_event(&mut self, event: AiEvent) {
        match event {
            AiEvent::Categorized(result) => {
                self.ai.busy = false;
                self.ai.progress = None;
                match result {
                    Ok(report) => {
                        if let Ok(store) = CategoriesStore::load(&self.categories_path) {
                            self.categories = store;
                        }
                        self.ai.error = None;
                        let message = format!(
                            "Категоризировано {}/{} треков",
                            report.categorized, report.total
                        );
                        self.ai.status = Some(message.clone());
                        if self.ai.auto_playlists {
                            let updated = self.create_auto_playlists();
                            self.notice(
                                format!("{message}; автоплейлистов обновлено: {updated}"),
                                false,
                            );
                        } else {
                            self.notice(message, false);
                        }
                        self.dirty = true;
                    }
                    Err(failure) => {
                        self.record_ai_failure(&failure);
                        self.ai.error = if failure.is_balance {
                            None
                        } else {
                            Some(failure.message.clone())
                        };
                        self.ai.status = None;
                        self.notice(failure.message, true);
                    }
                }
            }
            AiEvent::Searched(result) => {
                self.ai.searching = false;
                self.ai.search_done = true;
                self.ai.web_loading = false;
                match result {
                    Ok(outcome) => {
                        if let Some(failure) = &outcome.ai_failure {
                            self.record_ai_failure(failure);
                        }
                        self.ai.web_query = outcome.query;
                        self.ai.web_pool = outcome.candidates.clone();
                        self.ai.web_shown = 3;
                        self.ai.search_results.clear();
                        self.ai.search_error = None;
                        self.ai.web_error = None;
                        self.ai.search_note = outcome.note.or_else(|| {
                            (outcome.queries.len() > 1)
                                .then(|| format!("Запросы поиска: {}", outcome.queries.join("; ")))
                        });
                    }
                    Err(failure) => {
                        self.record_ai_failure(&failure);
                        self.ai.search_error = Some(failure.message.clone());
                        self.ai.web_pool.clear();
                        self.ai.web_shown = 0;
                        self.ai.search_results.clear();
                        self.ai.search_note = None;
                    }
                }
            }
            AiEvent::YtSearched(result) => {
                self.ai.yt_loading = false;
                match result {
                    Ok((query, candidates)) => {
                        self.ai.yt_query = query;
                        self.ai.yt_results = candidates;
                        self.ai.yt_error = None;
                        if self.ai.yt_results.is_empty() {
                            self.ai.yt_note =
                                Some("YouTube не вернул результатов — уточните запрос".into());
                        }
                    }
                    Err(err) => {
                        self.ai.yt_error = Some(err);
                    }
                }
            }
            AiEvent::YtVersion(result) => {
                self.ai.yt_checking = false;
                match &result {
                    Ok(version) => self.notice(format!("yt-dlp: {version}"), false),
                    Err(err) => self.notice(err.clone(), true),
                }
                self.ai.yt_version = Some(result);
            }
            AiEvent::YtUpdated(result) => {
                self.ai.yt_updating = false;
                match &result {
                    Ok(message) => self.notice(format!("yt-dlp обновлён: {message}"), false),
                    Err(err) => self.notice(err.clone(), true),
                }
                self.ai.yt_update_result = Some(result);
                self.check_ytdlp_version();
            }
            AiEvent::YtDownloaded(result) => {
                self.ai.yt_downloading = false;
                match &result {
                    Ok(path) => {
                        self.notice(format!("yt-dlp скачан: {path}"), false);
                        self.set_ytdlp_path(path.clone());
                    }
                    Err(err) => self.notice(err.clone(), true),
                }
                self.ai.yt_download_result = Some(result);
            }
            AiEvent::RecsProgress { done, total, title } => {
                self.ai.recs_progress = (done, total);
                self.ai.recs_progress_title = title;
            }
            AiEvent::RecsDone(outcome) => {
                self.ai.recs_loading = false;
                self.ai.recs_cancel = None;
                if outcome.cancelled {
                    return;
                }
                if let Some(error) = outcome.error {
                    self.ai.recs_error = Some(error);
                    self.ai.recs_offline = true;
                    self.ai.recs_offline_note = Some(
                        "Офлайн: показаны сохранённые рекомендации и полки из библиотеки"
                            .to_string(),
                    );
                    return;
                }
                self.ai.recs_error = None;
                self.ai.recs_offline = false;
                self.ai.recs_offline_note = None;
                let mut merged: Vec<Shelf> = self
                    .ai
                    .recs_shelves
                    .iter()
                    .filter(|shelf| !shelf.external)
                    .cloned()
                    .collect();
                merged.extend(outcome.shelves);
                self.ai.recs_shelves = merged.clone();
                let now = unix_now();
                self.ai.recs_generated_at = now;
                let cache_path = self.library.root().join("cache").join("recs.json");
                let new_cache = shelves_to_cache(merged, now);
                if let Err(err) = new_cache.save(&cache_path) {
                    log::warn!("не удалось сохранить cache/recs.json: {err}");
                }
            }
            AiEvent::ConnectionChecked(result) => {
                self.ai.checking = false;
                match result {
                    Ok(message) => {
                        self.ai.check_result = Some(Ok(message.clone()));
                        self.notice(message, false);
                    }
                    Err(failure) => {
                        self.record_ai_failure(&failure);
                        self.ai.check_result = Some(Err(failure.message.clone()));
                        self.notice(failure.message, true);
                    }
                }
            }
            AiEvent::WebSearched(result) => {
                self.ai.web_loading = false;
                match result {
                    Ok((query, candidates)) => {
                        self.ai.web_query = query;
                        self.ai.web_pool = candidates;
                        self.ai.web_shown = 0;
                        self.ai.web_error = None;
                        if self.ai.web_pool.is_empty() && self.ai.search_error.is_none() {
                            self.ai.search_note =
                                Some("YouTube не вернул результатов — уточните запрос".into());
                        }
                    }
                    Err(err) => {
                        self.ai.web_error = Some(err);
                    }
                }
            }
        }
    }
}

/// Remove cached category assignments (used by "Очистить кэш категорий").
pub fn clear_category_cache_files(
    categories_path: &std::path::Path,
    library_dir: &std::path::Path,
) {
    let _ = std::fs::remove_file(categories_path);
    let cache_path = library_dir.join("ai_cache.json");
    let mut cache = AiCache::load(&cache_path);
    cache.categories.clear();
    let _ = cache.save(&cache_path);
}
