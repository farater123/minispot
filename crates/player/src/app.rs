//! Application state, playback logic, persistence and hotkeys.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, Key, Modifiers};
use log::{info, warn};
use minispot_core::{
    track_match_score, unix_now, CategoriesStore, Config, Index, Library, PlayQueue, QueueChange,
    RepeatMode, SortKey, ThemeMode, Track, TrackEndBehavior, UserData,
};
use souvlaki::{MediaControlEvent, MediaPlayback, MediaPosition, SeekDirection};

use crate::ai_state::{AiEvent, AiState};
use crate::audio::{AudioEngine, PlaybackState};
use crate::audio_fx;
use crate::covers::CoverStore;
use crate::imports::{ImportEvent, ImportState};
use crate::mpris::Mpris;
use crate::settings::SettingsDraft;
use crate::streaming::{self, StreamEvent, StreamRequest};
use crate::theme::{self, Palette};

const SAVE_INTERVAL: Duration = Duration::from_secs(5);
const TOAST_LIFETIME: Duration = Duration::from_secs(4);
const DEFAULT_COVER_PNG: &[u8] = include_bytes!("../../../assets/default_cover.png");

/// Which section is shown in the central area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Library,
    Favorites,
    History,
    Playlist(String),
    Import,
    ImportLibrary,
    Youtube,
    Categories,
    AiSearch,
    Recommendations,
    Settings,
}

impl View {
    pub fn persisted(&self) -> String {
        match self {
            View::Library => "library".to_string(),
            View::Favorites => "favorites".to_string(),
            View::History => "history".to_string(),
            View::Playlist(id) => format!("playlist:{id}"),
            View::Import => "import".to_string(),
            View::ImportLibrary => "import_library".to_string(),
            View::Youtube => "youtube".to_string(),
            View::Categories => "categories".to_string(),
            View::AiSearch => "ai_search".to_string(),
            View::Recommendations => "recommendations".to_string(),
            View::Settings => "settings".to_string(),
        }
    }

    pub fn from_persisted(value: &str, user: &UserData) -> Self {
        match value {
            "favorites" => View::Favorites,
            "history" => View::History,
            "import" => View::Import,
            "import_library" => View::ImportLibrary,
            "youtube" => View::Youtube,
            "categories" => View::Categories,
            "ai_search" => View::AiSearch,
            "recommendations" => View::Recommendations,
            "settings" => View::Settings,
            other => {
                if let Some(id) = other.strip_prefix("playlist:") {
                    if user.playlist(id).is_some() {
                        return View::Playlist(id.to_string());
                    }
                }
                View::Library
            }
        }
    }
}

/// Modal dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    None,
    NewPlaylist { name: String },
    RenamePlaylist { id: String, name: String },
    DeletePlaylist { id: String },
    AddToPlaylist { track_id: String },
    AddTracks { playlist_id: String, search: String },
    ClearHistory,
}

/// UI intents applied after all panels have been drawn.
#[derive(Debug, Clone)]
pub enum Action {
    PlayList {
        ids: Vec<String>,
        start: usize,
    },
    PlayListShuffled {
        ids: Vec<String>,
    },
    TogglePlay,
    Next,
    Prev,
    Seek(f64),
    SetVolume(f32),
    ToggleShuffle,
    CycleRepeat,
    ToggleLike(String),
    Enqueue(String),
    PlayNext(String),
    RemoveFromQueue(String),
    JumpQueue(String),
    ClearQueue,
    ToggleQueue,
    ToggleFullscreen,
    ToggleTheme,
    SetAccent(String),
    SetSort(SortKey),
    ToggleSortDir,
    SetView(View),
    CloseModal,
    OpenNewPlaylist,
    OpenRenamePlaylist(String),
    OpenDeletePlaylist(String),
    OpenAddToPlaylist(String),
    OpenAddTracks(String),
    OpenClearHistory,
    NewPlaylist(String),
    RenamePlaylist {
        id: String,
        name: String,
    },
    DeletePlaylist(String),
    AddToPlaylist {
        playlist_id: String,
        track_id: String,
    },
    RemoveFromPlaylist {
        playlist_id: String,
        track_id: String,
    },
    MovePlaylistTrack {
        playlist_id: String,
        from: usize,
        to: usize,
        after: bool,
    },
    ClearHistory,
    ShowError(String),
}

/// Transient notification shown at the bottom.
pub struct Notice {
    pub text: String,
    pub is_error: bool,
    pub created: Instant,
}

/// Sort references to tracks using the persisted sort settings.
pub fn sorted_tracks(mut tracks: Vec<&Track>, key: SortKey, descending: bool) -> Vec<&Track> {
    match key {
        SortKey::Title => tracks.sort_by_cached_key(|t| {
            (
                t.display_title().to_lowercase(),
                t.display_artist().to_lowercase(),
                t.id.clone(),
            )
        }),
        SortKey::Artist => tracks.sort_by_cached_key(|t| {
            (
                t.display_artist().to_lowercase(),
                t.display_title().to_lowercase(),
                t.id.clone(),
            )
        }),
        SortKey::AddedAt => tracks.sort_by_cached_key(|t| (t.added_at, t.id.clone())),
        SortKey::Duration => tracks.sort_by_cached_key(|t| (t.duration, t.id.clone())),
    }
    if descending {
        tracks.reverse();
    }
    tracks
}

fn filter_refs<'a>(tracks: Vec<&'a Track>, query: &str) -> Vec<&'a Track> {
    let q = query.trim();
    if q.is_empty() {
        tracks
    } else {
        tracks
            .into_iter()
            .filter(|t| track_match_score(t, q).is_some())
            .collect()
    }
}

/// State of online (internet) playback through the stream cache.
#[derive(Default)]
pub struct OnlineState {
    /// Cache key of the stream being loaded/played.
    pub pending_id: Option<String>,
    /// Synthetic track shown in the player bar (not part of the library).
    pub track: Option<Track>,
    /// Page URL used to resolve/download the stream.
    pub source_url: Option<String>,
    pub buffering: bool,
    pub loaded: bool,
    pub bytes: u64,
    pub total: Option<u64>,
    pub done: bool,
    pub error: Option<String>,
    pub done_flag: Option<Arc<AtomicBool>>,
    pub failed_flag: Option<Arc<AtomicBool>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ViewKey {
    view: View,
    search: String,
    sort: SortKey,
    sort_desc: bool,
    revision: u64,
}

/// Cached ids for the current list view. Rebuilt only when the view, search
/// query, sort settings or user/library revision change, so scrolling and
/// playback do not re-sort the whole library every frame.
struct ViewCache {
    key: ViewKey,
    ids: Arc<Vec<String>>,
    total: usize,
}

pub struct App {
    pub library: Library,
    pub user: UserData,
    pub user_path: PathBuf,
    pub data_dir: PathBuf,
    pub queue: PlayQueue,
    pub engine: AudioEngine,
    pub covers: CoverStore,
    pub mpris: Mpris,
    pub palette: Palette,
    pub view: View,
    pub search: String,
    /// Debounced search value actually used for filtering (150–250 ms).
    pub search_applied: String,
    /// When the search field last changed; used to debounce filtering.
    pub search_edit_at: Option<Instant>,
    pub search_focused: bool,
    pub modal: Modal,
    pub modal_needs_focus: bool,
    pub show_queue: bool,
    pub now_playing_full: bool,
    pub current_id: Option<String>,
    /// Track id currently loaded into the audio engine (may differ from
    /// `current_id` right before a new track is loaded).
    pub loaded_for: Option<String>,
    pub position: f64,
    /// Last non-zero volume, restored when un-muting.
    pub volume_memory: f32,
    /// Position preview while the user drags the progress bar.
    pub seek_preview: Option<f64>,
    pub notice: Option<Notice>,
    pub dirty: bool,
    pub theme_dirty: bool,
    pub config: Config,
    pub config_path: PathBuf,
    pub config_dir: PathBuf,
    pub import: ImportState,
    pub import_tx: Sender<ImportEvent>,
    pub import_rx: Receiver<ImportEvent>,
    pub ctx: Context,
    pub categories: CategoriesStore,
    pub categories_path: PathBuf,
    pub ai: AiState,
    pub ai_tx: Sender<AiEvent>,
    pub ai_rx: Receiver<AiEvent>,
    pub settings: SettingsDraft,
    pub telegram: crate::telegram_ui::TelegramState,
    pub online: OnlineState,
    pub stream_tx: Sender<StreamEvent>,
    pub stream_rx: Receiver<StreamEvent>,
    /// ReplayGain gain factor of the loaded track (1.0 = no tag).
    pub normalization: f32,
    view_cache: Option<ViewCache>,
    view_revision: u64,
    last_save: Instant,
}

/// `Some(true)` when the operating system prefers a dark theme.
pub fn system_dark(ctx: &Context) -> Option<bool> {
    ctx.system_theme().map(|theme| theme == egui::Theme::Dark)
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        library_dir: PathBuf,
        data_dir: PathBuf,
        config_path: PathBuf,
        config_dir: PathBuf,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        let config = Config::load_or_default(&config_path).unwrap_or_default();

        let mut startup_notice: Option<(String, bool)> = None;

        let index_exists = library_dir.join("index.json").exists();
        let library = if index_exists {
            match Library::load(&library_dir) {
                Ok(lib) => lib,
                Err(err) => {
                    startup_notice =
                        Some((format!("Не удалось прочитать index.json: {err}"), true));
                    Library::from_index(library_dir.clone(), Index::default())
                }
            }
        } else {
            Library::from_index(library_dir.clone(), Index::default())
        };

        let user_path = data_dir.join("user_data.json");
        let mut user = match UserData::load_or_default(&user_path) {
            Ok(data) => data,
            Err(err) => {
                startup_notice = Some((
                    format!("user_data.json повреждён, взяты настройки по умолчанию: {err}"),
                    true,
                ));
                UserData::default()
            }
        };
        // `[ui]` in config.toml overrides the profile when present.
        if let Some(theme_mode) = config.ui.theme {
            user.theme = theme_mode;
        }
        if let Some(accent) = config.ui.accent.as_deref() {
            if theme::parse_hex(accent).is_some() {
                user.accent = accent.to_string();
            }
        }
        if let Some(scale) = config.ui.font_size {
            if scale.is_finite() {
                user.font_scale = scale.clamp(0.8, 1.4);
            }
        }
        if let Some(show) = config.ui.show_covers {
            user.show_covers = show;
        }
        if let Some(behavior) = config.ui.track_end {
            user.track_end = behavior;
        }
        if let Some(enabled) = config.ui.crossfade {
            user.crossfade = enabled;
        }
        if let Some(enabled) = config.ui.normalize_volume {
            user.normalize_volume = enabled;
        }
        let removed = user.prune_missing(|id| library.track(id).is_some());
        if removed > 0 {
            info!("очищено {removed} ссылок на отсутствующие в библиотеке треки");
        }
        if !index_exists && startup_notice.is_none() {
            startup_notice = Some((
                "Библиотека пуста. Запустите sync, чтобы скачать музыку из Telegram-канала."
                    .to_string(),
                false,
            ));
        }

        // Restore the queue (source order) and the current track.
        let mut queue = PlayQueue::new();
        queue.shuffle = user.shuffle;
        queue.repeat = user.repeat;
        queue.set_items(user.queue.clone(), None);
        if let Some(last) = user.last_track_id.clone() {
            if library.track(&last).is_some() {
                if !queue.items().iter().any(|id| id == &last) {
                    queue.enqueue(&last);
                }
                queue.jump_to(&last);
            }
        }

        let mut engine = AudioEngine::new(user.volume);
        if !engine.has_output_device() {
            warn!("аудиоустройство недоступно — воспроизведение эмулируется встроенным таймером");
        }
        let mut loaded_for = None;
        let mut position = 0.0;
        let mut normalization = 1.0;
        if let Some(last) = user.last_track_id.as_deref() {
            if let Some(track) = library.track(last) {
                let path = library.audio_path(track);
                normalization = audio_fx::replay_gain_factor(&path);
                match engine.load(&path, track.duration as f64) {
                    Ok(()) => {
                        engine.pause_at(user.last_position_secs);
                        // `Sink::try_seek` is processed asynchronously by the
                        // decoder thread, so `engine.position()` is still 0
                        // right after loading. Use the saved position until
                        // playback resumes and the engine reports the real one.
                        let max_pos = if track.duration > 0 {
                            f64::from(track.duration)
                        } else {
                            f64::MAX
                        };
                        position = user.last_position_secs.clamp(0.0, max_pos);
                        loaded_for = Some(last.to_string());
                    }
                    Err(err) => {
                        warn!("не удалось восстановить трек {last}: {err}");
                    }
                }
            }
        }
        let current_id = queue.current().map(str::to_string);

        let palette = Palette::new_with_system(user.theme, &user.accent, system_dark(ctx));
        theme::apply(ctx, &palette);
        ctx.set_zoom_factor(user.font_scale);

        let covers = CoverStore::new(ctx, DEFAULT_COVER_PNG);
        let mut mpris = Mpris::new(Some(ctx.clone()));
        if !mpris.available() {
            info!("MPRIS недоступен (нет D-Bus сессии) — системные медиа-клавиши отключены");
        }
        if let Some(track) = current_id.as_deref().and_then(|id| library.track(id)) {
            let cover = library.cover_path(track);
            mpris.set_track(track, cover.as_deref());
            if loaded_for.is_some() {
                mpris.set_playback(MediaPlayback::Paused { progress: None });
            }
            mpris.set_volume(user.volume as f64);
        }

        let view = View::from_persisted(user.last_view.as_deref().unwrap_or("library"), &user);
        let volume_memory = if user.volume > 0.001 {
            user.volume
        } else {
            0.8
        };
        let (import_tx, import_rx) = mpsc::channel();
        let (ai_tx, ai_rx) = mpsc::channel();
        let (stream_tx, stream_rx) = mpsc::channel();
        let categories_path = library_dir.join("categories.json");
        let categories = CategoriesStore::load(&categories_path).unwrap_or_default();
        let settings = SettingsDraft::from_config(&config, &user);
        let recs_cache =
            minispot_core::RecsCache::load(&library_dir.join("cache").join("recs.json"));
        let recs_fresh = config.recommendations.enabled
            && recs_cache.is_fresh(
                minispot_core::unix_now(),
                config.recommendations.refresh_hours,
            );

        Self {
            library,
            user,
            user_path,
            data_dir,
            queue,
            engine,
            covers,
            mpris,
            palette,
            view,
            search: String::new(),
            search_applied: String::new(),
            search_edit_at: None,
            search_focused: false,
            modal: Modal::None,
            modal_needs_focus: false,
            show_queue: false,
            now_playing_full: false,
            current_id,
            loaded_for,
            position,
            volume_memory,
            seek_preview: None,
            notice: startup_notice.map(|(text, is_error)| Notice {
                text,
                is_error,
                created: Instant::now(),
            }),
            dirty: removed > 0,
            theme_dirty: false,
            config,
            config_path,
            config_dir,
            import: ImportState::default(),
            import_tx,
            import_rx,
            ctx: ctx.clone(),
            categories,
            categories_path,
            ai: AiState {
                recs_shelves: if recs_fresh {
                    recs_cache.shelves
                } else {
                    Vec::new()
                },
                recs_generated_at: recs_cache.generated_at,
                ..AiState::default()
            },
            telegram: crate::telegram_ui::TelegramState::default(),
            online: OnlineState::default(),
            stream_tx,
            stream_rx,
            ai_tx,
            ai_rx,
            settings,
            normalization,
            view_cache: None,
            view_revision: 0,
            last_save: Instant::now(),
        }
    }

    // ----- lookups / derived lists -----------------------------------------

    pub fn current_track(&self) -> Option<&Track> {
        self.current_id
            .as_deref()
            .and_then(|id| self.library.track(id))
            .or(self.online.track.as_ref())
    }

    /// True when the track shown in the player bar is an online stream.
    pub fn is_online_playing(&self) -> bool {
        self.online.track.is_some()
            && self
                .current_id
                .as_deref()
                .map(|id| self.library.track(id).is_none())
                .unwrap_or(true)
    }

    /// Play a YouTube/web candidate directly from the internet: resolve the
    /// direct URL with yt-dlp, download into `cache/streams/` and start
    /// playing after ~256 KiB. Nothing is added to the library.
    pub fn play_online(
        &mut self,
        title: String,
        artist: String,
        duration: u32,
        source_url: String,
    ) {
        let input = source_url.trim().to_string();
        if input.is_empty() {
            self.notice("Нет ссылки для онлайн-прослушивания", true);
            return;
        }
        let id = streaming::cache_key(&input);
        if self.online.pending_id.as_deref() == Some(id.as_str()) && self.online.buffering {
            return;
        }
        self.engine.stop();
        self.current_id = None;
        self.loaded_for = None;
        self.position = 0.0;
        self.seek_preview = None;
        let done = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let track = Track {
            id: format!("online:{id}"),
            title: title.clone(),
            artist: artist.clone(),
            album: None,
            duration,
            path: String::new(),
            cover_path: None,
            added_at: unix_now(),
            tg_msg_id: 0,
            source: Some("youtube".to_string()),
            source_url: Some(input.clone()),
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        };
        self.online = OnlineState {
            pending_id: Some(id.clone()),
            track: Some(track),
            source_url: Some(input.clone()),
            buffering: true,
            loaded: false,
            bytes: 0,
            total: None,
            done: false,
            error: None,
            done_flag: Some(Arc::clone(&done)),
            failed_flag: Some(Arc::clone(&failed)),
        };
        let request = StreamRequest {
            id,
            input,
            cache_dir: streaming::streams_dir(self.library.root()),
            limit_mb: self.config.import.cache_limit_mb,
            importer: minispot_importers::ImporterConfig::from_import_config(&self.config.import),
            done,
            failed,
        };
        streaming::spawn_stream(request, self.stream_tx.clone(), self.ctx.clone());
        self.notice("Буферизация онлайн-потока…", false);
    }

    /// Poll stream worker events and start playback once ~256 KiB are cached.
    pub fn poll_stream_events(&mut self) {
        while let Ok(event) = self.stream_rx.try_recv() {
            match event {
                StreamEvent::Progress { id, bytes, total } => {
                    if self.online.pending_id.as_deref() == Some(id.as_str()) {
                        self.online.bytes = bytes;
                        self.online.total = total;
                    }
                }
                StreamEvent::Ready { id, path, duration } => {
                    if self.online.pending_id.as_deref() != Some(id.as_str()) || self.online.loaded
                    {
                        continue;
                    }
                    self.online.loaded = true;
                    self.online.buffering = false;
                    if let Some(track) = self.online.track.as_mut() {
                        if track.duration == 0 && duration > 0 {
                            track.duration = duration;
                        }
                        if let Ok(relative) = path.strip_prefix(self.library.root()) {
                            track.cached_path = Some(relative.display().to_string());
                        }
                    }
                    let done = self
                        .online
                        .done_flag
                        .clone()
                        .unwrap_or_else(|| Arc::new(AtomicBool::new(true)));
                    let failed = self
                        .online
                        .failed_flag
                        .clone()
                        .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
                    let duration_secs = self
                        .online
                        .track
                        .as_ref()
                        .map(|track| track.duration as f64)
                        .unwrap_or(duration as f64);
                    match self.engine.load_growing(&path, duration_secs, done, failed) {
                        Ok(()) => {
                            self.engine.set_volume(self.user.volume);
                            self.engine.play();
                            self.loaded_for = self
                                .online
                                .pending_id
                                .as_ref()
                                .map(|id| format!("online:{id}"));
                            self.position = 0.0;
                            self.seek_preview = None;
                            if let Some(track) = self.online.track.clone() {
                                self.mpris.set_track(&track, None);
                            }
                        }
                        Err(err) => {
                            self.online.error = Some(err.clone());
                            self.online.loaded = false;
                            self.notice(format!("Не удалось открыть онлайн-поток: {err}"), true);
                        }
                    }
                }
                StreamEvent::Completed { id, path } => {
                    if self.online.pending_id.as_deref() == Some(id.as_str()) {
                        self.online.done = true;
                        if let Some(track) = self.online.track.as_mut() {
                            if let Ok(relative) = path.strip_prefix(self.library.root()) {
                                track.cached_path = Some(relative.display().to_string());
                            }
                        }
                    }
                }
                StreamEvent::Failed { id, message } => {
                    if self.online.pending_id.as_deref() == Some(id.as_str()) {
                        self.online.buffering = false;
                        self.online.error = Some(message.clone());
                        let loaded_online = self
                            .loaded_for
                            .as_deref()
                            .map(|value| value.starts_with("online:"))
                            .unwrap_or(false);
                        if loaded_online {
                            self.stop_playback();
                        }
                        self.notice(format!("Онлайн-поток недоступен: {message}"), true);
                    }
                }
            }
        }
    }

    /// Enqueue the currently playing online track for saving into the library.
    pub fn save_online_to_library(&mut self) {
        let Some(track) = self.online.track.clone() else {
            self.notice("Нет онлайн-трека для сохранения", true);
            return;
        };
        let Some(url) = self.online.source_url.clone() else {
            self.notice("Неизвестна ссылка на источник", true);
            return;
        };
        let resolved = minispot_importers::ResolvedTrack {
            source: "youtube".to_string(),
            source_url: url,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: track.duration,
            thumbnail_url: None,
            match_query: None,
            entries: Vec::new(),
        };
        self.enqueue_resolved(&resolved, &[true], None);
        self.notice(
            "Сохранение добавлено в очередь импорта (экран «Импорт»)",
            false,
        );
    }

    pub fn library_tracks_filtered(&self) -> Vec<&Track> {
        let all: Vec<&Track> = self.library.tracks().iter().collect();
        sorted_tracks(
            filter_refs(all, &self.search_applied),
            self.user.sort,
            self.user.sort_desc,
        )
    }

    pub fn favorite_tracks(&self) -> Vec<&Track> {
        let liked: Vec<&Track> = self
            .library
            .tracks()
            .iter()
            .filter(|t| self.user.is_liked(&t.id))
            .collect();
        sorted_tracks(
            filter_refs(liked, &self.search_applied),
            self.user.sort,
            self.user.sort_desc,
        )
    }

    pub fn history_tracks(&self) -> Vec<&Track> {
        let q = self.search_applied.trim();
        self.user
            .history
            .iter()
            .filter_map(|entry| self.library.track(&entry.track_id))
            .filter(|t| q.is_empty() || track_match_score(t, q).is_some())
            .collect()
    }

    pub fn playlist_tracks(&self, playlist_id: &str) -> Vec<&Track> {
        let q = self.search_applied.trim();
        match self.user.playlist(playlist_id) {
            Some(playlist) => playlist
                .tracks
                .iter()
                .filter_map(|id| self.library.track(id))
                .filter(|t| q.is_empty() || track_match_score(t, q).is_some())
                .collect(),
            None => Vec::new(),
        }
    }

    /// Mark cached list views as stale (after user/library mutations).
    pub fn invalidate_view_cache(&mut self) {
        self.view_revision = self.view_revision.wrapping_add(1);
    }

    /// Return the cached ids for the active view, rebuilding on demand.
    fn ensure_view(&mut self) -> &ViewCache {
        let key = ViewKey {
            view: self.view.clone(),
            search: self.search_applied.clone(),
            sort: self.user.sort,
            sort_desc: self.user.sort_desc,
            revision: self.view_revision,
        };
        let needs = self
            .view_cache
            .as_ref()
            .map_or(true, |cache| cache.key != key);
        if needs {
            let (ids, total) = {
                let tracks = match &self.view {
                    View::Library => self.library_tracks_filtered(),
                    View::Favorites => self.favorite_tracks(),
                    View::History => self.history_tracks(),
                    View::Playlist(id) => self.playlist_tracks(id),
                    View::Import
                    | View::ImportLibrary
                    | View::Youtube
                    | View::Categories
                    | View::AiSearch
                    | View::Recommendations
                    | View::Settings => Vec::new(),
                };
                let total = match &self.view {
                    View::Library => self.library.tracks().len(),
                    View::Favorites => self
                        .library
                        .tracks()
                        .iter()
                        .filter(|t| self.user.is_liked(&t.id))
                        .count(),
                    View::History => self.user.history.len(),
                    View::Playlist(id) => self
                        .user
                        .playlist(id)
                        .map(|playlist| playlist.tracks.len())
                        .unwrap_or(0),
                    _ => 0,
                };
                let ids: Vec<String> = tracks.into_iter().map(|t| t.id.clone()).collect();
                (ids, total)
            };
            self.view_cache = Some(ViewCache {
                key,
                ids: Arc::new(ids),
                total,
            });
        }
        self.view_cache.as_ref().expect("view cache was just built")
    }

    /// Ids of the tracks currently listed in the active view (cached).
    pub fn view_ids(&mut self) -> Arc<Vec<String>> {
        self.ensure_view().ids.clone()
    }

    /// Number of items in the active view before the search filter.
    pub fn view_total(&mut self) -> usize {
        self.ensure_view().total
    }

    /// Position that should be shown on the progress bar.
    pub fn shown_position(&self) -> f64 {
        self.seek_preview.unwrap_or(self.position)
    }

    // ----- notices / modal helpers -----------------------------------------

    pub fn notice(&mut self, text: impl Into<String>, is_error: bool) {
        self.notice = Some(Notice {
            text: text.into(),
            is_error,
            created: Instant::now(),
        });
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.modal = modal;
        self.modal_needs_focus = true;
    }

    pub fn playlist_name(&self, id: &str) -> Option<&str> {
        self.user.playlist(id).map(|p| p.name.as_str())
    }

    // ----- persistence ------------------------------------------------------

    pub fn persist(&mut self) {
        self.user.volume = self.engine.volume().clamp(0.0, 1.0);
        self.user.shuffle = self.queue.shuffle;
        self.user.repeat = self.queue.repeat;
        self.user.queue = self.queue.items().to_vec();
        self.user.last_track_id = self.current_id.clone();
        self.user.last_position_secs = if self.engine.state() == PlaybackState::Stopped {
            0.0
        } else {
            self.shown_position().max(0.0)
        };
        self.user.last_view = Some(self.view.persisted());
        if let Some(id) = self.current_id.clone() {
            self.user
                .update_played_secs(&id, self.position.max(0.0) as u32);
        }
        self.user.sanitize();
        if let Err(err) = self.user.save(&self.user_path) {
            warn!("не удалось сохранить {}: {err}", self.user_path.display());
        }
        self.last_save = Instant::now();
        self.dirty = false;
    }

    // ----- playback control -------------------------------------------------

    fn play_list(&mut self, ids: Vec<String>, start: usize) {
        self.start_list(ids, start, self.user.shuffle);
    }

    fn play_list_shuffled(&mut self, ids: Vec<String>) {
        // Pressing "Перемешать" again turns shuffle off while keeping the
        // current track and restoring the source order.
        if self.queue.shuffle {
            self.toggle_shuffle();
            return;
        }
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| self.library.track(id).is_some())
            .collect();
        if ids.is_empty() {
            self.notice("Нет треков для воспроизведения", false);
            return;
        }
        self.queue.repeat = self.user.repeat;
        // Build the whole list shuffled from scratch, then start the first
        // track of the shuffled order (not necessarily the first in view).
        self.queue.shuffle = false;
        self.queue.set_items(ids, None);
        self.queue.set_shuffle(true);
        self.user.shuffle = true;
        self.queue.start();
        self.play_current(self.queue.len().max(1));
    }

    fn start_list(&mut self, ids: Vec<String>, start: usize, shuffle: bool) {
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| self.library.track(id).is_some())
            .collect();
        if ids.is_empty() {
            self.notice("Нет треков для воспроизведения", false);
            return;
        }
        let start = start.min(ids.len() - 1);
        self.queue.repeat = self.user.repeat;
        // Build the order without shuffle first so the chosen track is placed
        // at the cursor, then (if needed) shuffle the tail around it.
        self.queue.shuffle = false;
        self.queue.set_items(ids, Some(start));
        if shuffle {
            self.queue.set_shuffle(true);
        }
        self.user.shuffle = self.queue.shuffle;
        self.play_current(self.queue.len().max(1));
    }

    fn play_current(&mut self, attempts_left: usize) {
        let Some(id) = self.queue.current().map(str::to_string) else {
            self.stop_playback();
            return;
        };
        let Some(track) = self.library.track(&id).cloned() else {
            warn!("трек {id} отсутствует в библиотеке");
            if attempts_left > 0 {
                if let QueueChange::Play(_) = self.queue.next(true) {
                    self.play_current(attempts_left - 1);
                    return;
                }
            }
            self.notice("Трек отсутствует в библиотеке", true);
            self.stop_playback();
            return;
        };
        self.online = OnlineState::default();
        let path = self.library.audio_path(&track);
        self.normalization = audio_fx::replay_gain_factor(&path);
        if let Err(err) = self.engine.load(&path, track.duration as f64) {
            warn!("не удалось загрузить {}: {err}", path.display());
            if attempts_left > 0 {
                if let QueueChange::Play(_) = self.queue.next(true) {
                    self.play_current(attempts_left - 1);
                    return;
                }
            }
            self.notice(
                format!(
                    "Не удалось воспроизвести «{}»: {err}",
                    track.display_title()
                ),
                true,
            );
            self.stop_playback();
            return;
        }
        self.engine.set_volume(self.user.volume);
        self.engine.play();
        self.current_id = Some(id.clone());
        self.loaded_for = Some(id.clone());
        self.position = 0.0;
        self.seek_preview = None;
        self.user.record_play(&id, unix_now());
        let cover = self.library.cover_path(&track);
        self.mpris.set_track(&track, cover.as_deref());
        self.dirty = true;
    }

    fn stop_playback(&mut self) {
        self.engine.stop();
        self.online = OnlineState::default();
        self.loaded_for = None;
        self.position = 0.0;
        self.seek_preview = None;
        self.current_id = self.queue.current().map(str::to_string);
        self.mpris.set_playback(MediaPlayback::Stopped);
        self.dirty = true;
    }

    fn toggle_play(&mut self) {
        if self.engine.is_playing() {
            self.engine.pause();
            self.position = self.engine.position();
            self.dirty = true;
            return;
        }
        let current_loaded = self.current_id.is_some() && self.loaded_for == self.current_id;
        if current_loaded && self.engine.is_paused() {
            self.engine.play();
            self.dirty = true;
            return;
        }
        if self.current_id.is_some() && self.queue.current() == self.current_id.as_deref() {
            self.play_current(self.queue.len().max(1));
            return;
        }
        if self.queue.current().is_some() {
            self.play_current(self.queue.len().max(1));
            return;
        }
        if !self.queue.is_empty() {
            if let QueueChange::Play(_) = self.queue.start() {
                self.play_current(self.queue.len().max(1));
            }
            return;
        }
        let ids = self.view_ids();
        if ids.is_empty() {
            self.notice("Библиотека пуста — добавьте треки через sync", false);
            return;
        }
        self.play_list((*ids).clone(), 0);
    }

    fn next_manual(&mut self) {
        match self.queue.next(false) {
            QueueChange::Play(_) => self.play_current(self.queue.len().max(1)),
            QueueChange::Stop => self.stop_playback(),
            QueueChange::Unchanged => {}
        }
    }

    fn previous(&mut self) {
        if self.position > 3.0 {
            self.seek_to(0.0);
            return;
        }
        match self.queue.previous() {
            QueueChange::Play(_) => self.play_current(self.queue.len().max(1)),
            QueueChange::Stop => self.stop_playback(),
            QueueChange::Unchanged => self.stop_playback(),
        }
    }

    fn handle_track_finished(&mut self) {
        if self.user.track_end == TrackEndBehavior::Stop {
            self.stop_playback();
            return;
        }
        match self.queue.next(true) {
            QueueChange::Play(_) => self.play_current(self.queue.len().max(1)),
            QueueChange::Stop => self.stop_playback(),
            QueueChange::Unchanged => {}
        }
    }

    fn seek_to(&mut self, secs: f64) {
        let clamped = secs.max(0.0);
        match self.engine.seek(clamped) {
            Ok(()) => {
                self.position = clamped;
                self.seek_preview = None;
                self.dirty = true;
            }
            Err(err) => {
                self.seek_preview = None;
                self.notice(format!("Перемотка не удалась: {err}"), true);
            }
        }
    }

    fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        if (volume - self.user.volume).abs() < 0.0005 {
            return;
        }
        self.user.volume = volume;
        self.engine.set_volume(volume);
        self.mpris.set_volume(volume as f64);
        self.dirty = true;
    }

    fn toggle_shuffle(&mut self) {
        let enabled = self.queue.toggle_shuffle();
        self.user.shuffle = enabled;
        self.notice(
            if enabled {
                "Перемешивание включено"
            } else {
                "Перемешивание выключено"
            },
            false,
        );
        self.dirty = true;
    }

    fn cycle_repeat(&mut self) {
        self.queue.repeat = self.queue.repeat.cycled();
        self.user.repeat = self.queue.repeat;
        let label = match self.queue.repeat {
            RepeatMode::Off => "Повтор выключен",
            RepeatMode::All => "Повтор: все треки",
            RepeatMode::One => "Повтор: один трек",
        };
        self.notice(label, false);
        self.dirty = true;
    }

    fn enqueue(&mut self, track_id: String) {
        if self.library.track(&track_id).is_none() {
            return;
        }
        if self.queue.enqueue(&track_id) {
            self.notice("Добавлено в очередь", false);
            self.dirty = true;
        } else {
            self.notice("Трек уже в очереди", false);
        }
    }

    fn play_next(&mut self, track_id: String) {
        if self.library.track(&track_id).is_none() {
            return;
        }
        if self.queue.play_next(&track_id) {
            self.notice("Трек будет сыгран следующим", false);
            self.dirty = true;
        } else {
            self.notice("Трек уже в очереди", false);
        }
    }

    fn remove_from_queue(&mut self, track_id: &str) {
        match self.queue.remove(track_id) {
            QueueChange::Play(_) => {
                self.dirty = true;
                self.play_current(self.queue.len().max(1));
            }
            QueueChange::Stop => {
                self.stop_playback();
            }
            QueueChange::Unchanged => {
                self.dirty = true;
            }
        }
    }

    fn jump_queue(&mut self, track_id: &str) {
        if self.queue.jump_to(track_id) {
            self.play_current(self.queue.len().max(1));
        }
    }

    fn toggle_like(&mut self, track_id: &str) {
        if self.library.track(track_id).is_none() {
            return;
        }
        self.user.toggle_like(track_id);
        self.dirty = true;
    }

    fn open_new_playlist(&mut self) {
        let number = self.user.playlists.len() + 1;
        self.open_modal(Modal::NewPlaylist {
            name: format!("Новый плейлист {number}"),
        });
    }

    fn submit_new_playlist(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.notice("Название плейлиста не может быть пустым", true);
            return;
        }
        let base = unix_now();
        let mut id = format!("pl_{base}");
        let mut suffix = 1;
        while self.user.playlist(&id).is_some() {
            id = format!("pl_{base}_{suffix}");
            suffix += 1;
        }
        match self.user.create_playlist(id.clone(), name, base) {
            Ok(_) => {
                self.modal = Modal::None;
                self.view = View::Playlist(id);
                self.search.clear();
                self.search_applied.clear();
                self.search_edit_at = None;
                self.invalidate_view_cache();
                self.notice(format!("Плейлист «{name}» создан"), false);
                self.dirty = true;
            }
            Err(err) => self.notice(format!("Не удалось создать плейлист: {err}"), true),
        }
    }

    fn submit_rename_playlist(&mut self, id: &str, name: &str) {
        match self.user.rename_playlist(id, name) {
            Ok(()) => {
                self.modal = Modal::None;
                self.dirty = true;
            }
            Err(err) => self.notice(err.to_string(), true),
        }
    }

    fn submit_add_to_playlist(&mut self, playlist_id: &str, track_id: &str) {
        let playlist_name = self
            .user
            .playlist(playlist_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        match self.user.add_to_playlist(playlist_id, track_id) {
            Ok(true) => {
                self.notice(format!("Добавлено в плейлист «{playlist_name}»"), false);
                self.dirty = true;
            }
            Ok(false) => self.notice("Трек уже есть в этом плейлисте", false),
            Err(err) => self.notice(err.to_string(), true),
        }
    }

    fn apply(&mut self, action: Action) {
        let affects_view = matches!(
            &action,
            Action::ToggleLike(_)
                | Action::SetSort(_)
                | Action::ToggleSortDir
                | Action::SetView(_)
                | Action::NewPlaylist(_)
                | Action::RenamePlaylist { .. }
                | Action::DeletePlaylist(_)
                | Action::AddToPlaylist { .. }
                | Action::RemoveFromPlaylist { .. }
                | Action::MovePlaylistTrack { .. }
                | Action::ClearHistory
        );
        match action {
            Action::PlayList { ids, start } => self.play_list(ids, start),
            Action::PlayListShuffled { ids } => self.play_list_shuffled(ids),
            Action::TogglePlay => self.toggle_play(),
            Action::Next => self.next_manual(),
            Action::Prev => self.previous(),
            Action::Seek(secs) => self.seek_to(secs),
            Action::SetVolume(volume) => self.set_volume(volume),
            Action::ToggleShuffle => self.toggle_shuffle(),
            Action::CycleRepeat => self.cycle_repeat(),
            Action::ToggleLike(id) => self.toggle_like(&id),
            Action::Enqueue(id) => self.enqueue(id),
            Action::PlayNext(id) => self.play_next(id),
            Action::RemoveFromQueue(id) => self.remove_from_queue(&id),
            Action::JumpQueue(id) => self.jump_queue(&id),
            Action::ClearQueue => {
                self.queue.clear();
                self.stop_playback();
            }
            Action::ToggleQueue => self.show_queue = !self.show_queue,
            Action::ToggleFullscreen => self.now_playing_full = !self.now_playing_full,
            Action::ToggleTheme => {
                self.user.theme = if self.palette.dark {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                self.theme_dirty = true;
                self.dirty = true;
            }
            Action::SetAccent(color) => {
                if theme::parse_hex(&color).is_none() {
                    self.notice("Некорректный цвет акцента (нужен #RRGGBB)", true);
                } else {
                    self.user.accent = color;
                    self.theme_dirty = true;
                    self.dirty = true;
                }
            }
            Action::SetSort(key) => {
                self.user.sort = key;
                self.dirty = true;
            }
            Action::ToggleSortDir => {
                self.user.sort_desc = !self.user.sort_desc;
                self.dirty = true;
            }
            Action::SetView(view) => {
                self.view = view;
                self.search.clear();
                self.search_applied.clear();
                self.search_edit_at = None;
                self.search_focused = false;
                self.dirty = true;
            }
            Action::CloseModal => self.modal = Modal::None,
            Action::OpenNewPlaylist => self.open_new_playlist(),
            Action::OpenRenamePlaylist(id) => {
                if let Some(name) = self.user.playlist(&id).map(|p| p.name.clone()) {
                    self.open_modal(Modal::RenamePlaylist { id, name });
                }
            }
            Action::OpenDeletePlaylist(id) => {
                if self.user.playlist(&id).is_some() {
                    self.open_modal(Modal::DeletePlaylist { id });
                }
            }
            Action::OpenAddToPlaylist(track_id) => {
                if self.library.track(&track_id).is_some() {
                    self.open_modal(Modal::AddToPlaylist { track_id });
                }
            }
            Action::OpenAddTracks(playlist_id) => {
                if self.user.playlist(&playlist_id).is_some() {
                    self.open_modal(Modal::AddTracks {
                        playlist_id,
                        search: String::new(),
                    });
                }
            }
            Action::OpenClearHistory => {
                if !self.user.history.is_empty() {
                    self.open_modal(Modal::ClearHistory);
                }
            }
            Action::NewPlaylist(name) => self.submit_new_playlist(&name),
            Action::RenamePlaylist { id, name } => self.submit_rename_playlist(&id, &name),
            Action::DeletePlaylist(id) => {
                if self.user.delete_playlist(&id) {
                    if self.view == View::Playlist(id.clone()) {
                        self.view = View::Library;
                    }
                    self.dirty = true;
                }
                self.modal = Modal::None;
            }
            Action::AddToPlaylist {
                playlist_id,
                track_id,
            } => {
                let keep_open = matches!(self.modal, Modal::AddTracks { .. });
                self.submit_add_to_playlist(&playlist_id, &track_id);
                if !keep_open {
                    self.modal = Modal::None;
                }
            }
            Action::RemoveFromPlaylist {
                playlist_id,
                track_id,
            } => {
                if let Ok(true) = self.user.remove_from_playlist(&playlist_id, &track_id) {
                    self.dirty = true;
                }
            }
            Action::MovePlaylistTrack {
                playlist_id,
                from,
                to,
                after,
            } => {
                if let Some(playlist) = self.user.playlist_mut(&playlist_id) {
                    if playlist.move_track_relative(from, to, after) {
                        self.dirty = true;
                    }
                }
            }
            Action::ClearHistory => {
                self.user.clear_history();
                self.modal = Modal::None;
                self.dirty = true;
            }
            Action::ShowError(message) => self.notice(message, true),
        }
        if affects_view {
            self.invalidate_view_cache();
        }
    }

    // ----- input handling ---------------------------------------------------

    fn handle_hotkeys(&mut self, ctx: &Context) {
        if self.modal != Modal::None || self.search_focused || ctx.wants_keyboard_input() {
            return;
        }
        let mut toggle = false;
        let mut next = false;
        let mut prev = false;
        let mut seek_delta = 0.0;
        let mut volume_delta = 0.0;
        let mut close_full = false;
        let mut focus_search = false;

        ctx.input_mut(|i| {
            let none = Modifiers::NONE;
            if i.consume_key(none, Key::Slash) || i.consume_key(Modifiers::COMMAND, Key::F) {
                focus_search = true;
            }
            if i.consume_key(none, Key::Space) {
                toggle = true;
            }
            if i.consume_key(none, Key::ArrowLeft) {
                seek_delta -= 5.0;
            }
            if i.consume_key(none, Key::ArrowRight) {
                seek_delta += 5.0;
            }
            if i.consume_key(none, Key::ArrowUp) {
                volume_delta += 0.05;
            }
            if i.consume_key(none, Key::ArrowDown) {
                volume_delta -= 0.05;
            }
            if i.consume_key(none, Key::N) || i.consume_key(Modifiers::SHIFT, Key::N) {
                next = true;
            }
            if i.consume_key(none, Key::P) || i.consume_key(Modifiers::SHIFT, Key::P) {
                prev = true;
            }
            if self.now_playing_full && i.consume_key(none, Key::Escape) {
                close_full = true;
            }
        });

        if focus_search {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(crate::ui::SEARCH_FIELD_ID)));
        }
        if toggle {
            self.toggle_play();
        }
        if next {
            self.next_manual();
        }
        if prev {
            self.previous();
        }
        if seek_delta != 0.0 {
            let target = self.position + seek_delta;
            self.seek_to(target);
        }
        if volume_delta != 0.0 {
            self.set_volume(self.user.volume + volume_delta);
        }
        if close_full {
            self.now_playing_full = false;
        }
    }

    fn handle_mpris_events(&mut self, ctx: &Context) {
        let events = self.mpris.events();
        for event in events {
            match event {
                MediaControlEvent::Play => {
                    if !self.engine.is_playing() {
                        self.toggle_play();
                    }
                }
                MediaControlEvent::Pause => {
                    if self.engine.is_playing() {
                        self.toggle_play();
                    }
                }
                MediaControlEvent::Toggle => self.toggle_play(),
                MediaControlEvent::Next => self.next_manual(),
                MediaControlEvent::Previous => self.previous(),
                MediaControlEvent::Stop => self.stop_playback(),
                MediaControlEvent::Seek(direction) => {
                    let delta = match direction {
                        SeekDirection::Forward => 5.0,
                        SeekDirection::Backward => -5.0,
                    };
                    self.seek_to(self.position + delta);
                }
                MediaControlEvent::SeekBy(direction, duration) => {
                    let secs = duration.as_secs_f64();
                    let delta = match direction {
                        SeekDirection::Forward => secs,
                        SeekDirection::Backward => -secs,
                    };
                    self.seek_to(self.position + delta);
                }
                MediaControlEvent::SetPosition(MediaPosition(position)) => {
                    self.seek_to(position.as_secs_f64());
                }
                MediaControlEvent::SetVolume(volume) => self.set_volume(volume as f32),
                MediaControlEvent::Raise => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                MediaControlEvent::Quit => {
                    self.persist();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => {}
            }
        }
    }

    fn sync_mpris(&mut self) {
        let state = self.engine.state();
        match state {
            PlaybackState::Stopped => self.mpris.set_playback(MediaPlayback::Stopped),
            // Playing/paused updates carry the current position, throttled
            // inside Mpris so the desktop media widget shows a live bar.
            _ => {
                let position = Duration::from_secs_f64(self.position.max(0.0));
                self.mpris.set_progress(state, position);
            }
        }
        self.mpris.set_volume(self.user.volume as f64);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.theme_dirty {
            self.palette =
                Palette::new_with_system(self.user.theme, &self.user.accent, system_dark(ctx));
            theme::apply(ctx, &self.palette);
            ctx.set_zoom_factor(self.user.font_scale);
            self.theme_dirty = false;
        }

        self.covers.poll(ctx);
        // Debounce search filtering (180 ms) so typing does not re-filter and
        // re-sort a 10k library on every keystroke.
        const SEARCH_DEBOUNCE: Duration = Duration::from_millis(180);
        if self.search != self.search_applied {
            let elapsed = self
                .search_edit_at
                .map(|at| at.elapsed())
                .unwrap_or(SEARCH_DEBOUNCE);
            if elapsed >= SEARCH_DEBOUNCE {
                self.search_applied = self.search.clone();
                self.search_edit_at = None;
                self.invalidate_view_cache();
            } else {
                ctx.request_repaint_after(SEARCH_DEBOUNCE - elapsed);
            }
        }
        self.poll_import_events();
        self.poll_ai_events();
        self.poll_stream_events();
        if self.online.buffering {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some((kind, success)) = self.telegram.poll() {
            if kind == crate::telegram_ui::JobKind::Sync && success {
                self.reload_library_from_disk();
            }
            ctx.request_repaint();
        }
        if self.telegram.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }

        // Advance playback position and detect the end of a track.
        if self.engine.is_playing() {
            if self.seek_preview.is_none() {
                self.position = self.engine.position();
            }
            self.dirty = true;
            if self.engine.is_finished() {
                self.handle_track_finished();
            }
        } else if let Some(preview) = self.seek_preview {
            self.position = preview;
        }

        // Optional ReplayGain normalisation and short fade in/out.
        if self.engine.state() != PlaybackState::Stopped {
            let norm = if self.user.normalize_volume {
                self.normalization
            } else {
                1.0
            };
            let duration = self
                .current_track()
                .map(|t| t.duration as f64)
                .filter(|d| *d > 0.0)
                .unwrap_or_else(|| self.engine.duration());
            let volume = audio_fx::effective_volume(
                self.user.volume,
                norm,
                self.position,
                duration,
                self.user.crossfade,
            );
            self.engine.set_volume(volume);
        }

        // Keep only the big cover of the currently displayed track.
        let big_key = if self.now_playing_full {
            self.current_id.as_deref().map(|id| format!("big:{id}"))
        } else {
            None
        };
        self.covers.keep_only_big(big_key.as_deref());

        self.handle_hotkeys(ctx);
        self.handle_mpris_events(ctx);

        let mut actions: Vec<Action> = Vec::new();
        if self.now_playing_full {
            crate::ui::now_playing::show(self, ctx, &mut actions);
        } else {
            crate::ui::player_bar::show(self, ctx, &mut actions);
            crate::ui::sidebar::show(self, ctx, &mut actions);
            crate::ui::queue::show(self, ctx, &mut actions);
            match self.view {
                View::Import => crate::ui::import::show(self, ctx, &mut actions),
                View::ImportLibrary => crate::ui::import::show_library(self, ctx, &mut actions),
                View::Youtube => crate::ui::youtube::show(self, ctx, &mut actions),
                View::Categories => crate::ui::categories::show(self, ctx, &mut actions),
                View::AiSearch => crate::ui::ai_search::show(self, ctx, &mut actions),
                View::Recommendations => crate::ui::recommendations::show(self, ctx, &mut actions),
                View::Settings => crate::ui::settings::show(self, ctx, &mut actions),
                _ => crate::ui::library::show(self, ctx, &mut actions),
            }
        }
        crate::ui::modals::show(self, ctx, &mut actions);
        crate::ui::notice_bar::show(self, ctx);

        for action in actions {
            self.apply(action);
        }
        self.sync_mpris();

        // Periodic autosave (and on window close).
        if ctx.input(|i| i.viewport().close_requested())
            || (self.dirty && self.last_save.elapsed() >= SAVE_INTERVAL)
        {
            self.persist();
        }

        // Notice expiry.
        if let Some(notice) = &self.notice {
            if notice.created.elapsed() > TOAST_LIFETIME {
                self.notice = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }

        // Repaint policy: 10 fps while playing, on demand otherwise. This
        // keeps CPU usage at ~0% when paused with no UI interactions.
        if self.engine.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.covers.has_pending()
            || self.import.resolving
            || self.import.lib_resolving
            || self.import.queue_running
            || self.ai.busy
            || self.ai.searching
            || self.ai.web_loading
            || self.ai.checking
            || self.ai.recs_loading
        {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if self.dirty {
            // Wake up once the autosave deadline is reached even if the user
            // does not move the mouse (e.g. after renaming a playlist).
            let wait = SAVE_INTERVAL.saturating_sub(self.last_save.elapsed());
            ctx.request_repaint_after(wait.max(Duration::from_millis(50)));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, title: &str, artist: &str, duration: u32, added_at: i64) -> Track {
        Track {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: None,
            duration,
            path: format!("audio/{id}.mp3"),
            cover_path: None,
            added_at,
            tg_msg_id: 0,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        }
    }

    #[test]
    fn sorts_tracks_by_every_key_and_direction() {
        let a = sample("a", "beta", "Zed", 300, 100);
        let b = sample("b", "Alpha", "alpha", 100, 300);
        let c = sample("c", "gamma", "Mike", 200, 200);
        let refs = || vec![&a, &b, &c];

        let ids = |list: Vec<&Track>| list.into_iter().map(|t| t.id.clone()).collect::<Vec<_>>();

        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::Title, false)),
            ["b", "a", "c"]
        );
        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::Title, true)),
            ["c", "a", "b"]
        );
        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::Artist, false)),
            ["b", "c", "a"]
        );
        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::AddedAt, false)),
            ["a", "c", "b"]
        );
        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::AddedAt, true)),
            ["b", "c", "a"]
        );
        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::Duration, false)),
            ["b", "c", "a"]
        );
        assert_eq!(
            ids(sorted_tracks(refs(), SortKey::Duration, true)),
            ["a", "c", "b"]
        );
    }

    #[test]
    fn handles_ten_thousand_tracks_quickly() {
        let tracks: Vec<Track> = (0..10_000)
            .map(|i| {
                sample(
                    &format!("t{i:05}"),
                    &format!("Track {:05}", (i * 7919) % 10_000),
                    &format!("Artist {}", (i * 104_729) % 997),
                    (i % 400) as u32,
                    i as i64,
                )
            })
            .collect();
        let started = Instant::now();
        for key in [
            SortKey::Title,
            SortKey::Artist,
            SortKey::AddedAt,
            SortKey::Duration,
        ] {
            let refs: Vec<&Track> = tracks.iter().collect();
            let sorted = sorted_tracks(refs, key, false);
            assert_eq!(sorted.len(), 10_000);
            let filtered = filter_refs(sorted, "track 00");
            assert!(!filtered.is_empty());
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "sorting/filtering 10k tracks took {elapsed:?}"
        );
        eprintln!("10k sort+filter x4 took {elapsed:?}");
    }

    #[test]
    fn view_roundtrips_through_persisted_string() {
        let mut user = UserData::default();
        user.create_playlist("pl_1", "Дорога", 1)
            .expect("create playlist");
        assert_eq!(View::Library.persisted(), "library");
        assert_eq!(View::Favorites.persisted(), "favorites");
        assert_eq!(View::History.persisted(), "history");
        assert_eq!(View::Playlist("pl_1".into()).persisted(), "playlist:pl_1");

        assert_eq!(View::from_persisted("library", &user), View::Library);
        assert_eq!(View::from_persisted("favorites", &user), View::Favorites);
        assert_eq!(View::from_persisted("history", &user), View::History);
        assert_eq!(
            View::from_persisted("playlist:pl_1", &user),
            View::Playlist("pl_1".into())
        );
        assert_eq!(
            View::from_persisted("playlist:missing", &user),
            View::Library
        );
        assert_eq!(View::from_persisted("nonsense", &user), View::Library);
    }
}
