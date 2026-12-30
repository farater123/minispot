//! AI integration: track categorisation and semantic search through an
//! OpenAI-compatible chat API (tooken.club by default).
//!
//! Only `track_id`, `title` and `artist` are sent to the LLM — never file
//! paths or other local data. Requests are rate-limited, retried with
//! exponential backoff and cached in `library/ai_cache.json`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::config::AiConfig;
use crate::{storage, track_match_score, Category, Index, Track};

/// Error returned by the AI client. `InsufficientBalance` is separated so the
/// UI can tell the user that the key stopped working because the balance is
/// empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    /// No API key configured.
    MissingKey,
    /// HTTP 402 or the provider explicitly reports an empty balance/quota.
    InsufficientBalance { message: String },
    /// HTTP 401/403: the key is invalid or revoked.
    Unauthorized { message: String },
    /// Network failure or timeout after all retries.
    Network(String),
    /// The provider returned something that is not a valid completion/JSON.
    InvalidResponse(String),
    /// Local cache or configuration problem.
    Io(String),
    /// Invalid configuration (e.g. insecure base_url).
    InvalidConfig(String),
}

impl AiError {
    pub fn is_balance(&self) -> bool {
        matches!(self, AiError::InsufficientBalance { .. })
    }

    /// True when the user has to fix the key/settings before retrying.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            AiError::MissingKey
                | AiError::InsufficientBalance { .. }
                | AiError::Unauthorized { .. }
        )
    }

    /// Short status text stored on the key profile in settings.
    pub fn key_status(&self) -> Option<&'static str> {
        match self {
            AiError::InsufficientBalance { .. } => Some("баланс закончился"),
            AiError::Unauthorized { .. } => Some("неверный или отозванный ключ"),
            _ => None,
        }
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AiError::MissingKey => write!(
                f,
                "API-ключ ИИ не задан. Откройте Настройки → ИИ и вставьте ключ (или добавьте свой профиль ключа)."
            ),
            AiError::InsufficientBalance { message } => write!(
                f,
                "API-ключ не работает: баланс закончился. Пополните баланс у провайдера или укажите другой ключ в Настройках → ИИ. ({message})"
            ),
            AiError::Unauthorized { message } => write!(
                f,
                "API-ключ отклонён провайдером (неверный или отозванный ключ): {message}"
            ),
            AiError::Network(message) => write!(f, "Сетевая ошибка при обращении к ИИ: {message}"),
            AiError::InvalidResponse(message) => {
                write!(f, "Некорректный ответ ИИ: {message}")
            }
            AiError::Io(message) => write!(f, "Ошибка кэша ИИ: {message}"),
            AiError::InvalidConfig(message) => write!(f, "Ошибка настроек ИИ: {message}"),
        }
    }
}

impl std::error::Error for AiError {}

/// Where a search candidate came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CandidateSource {
    /// Found in the local library by fuzzy search.
    #[default]
    Local,
    /// Chosen from the local library by the LLM.
    Ai,
    /// Found on YouTube by yt-dlp (can be downloaded).
    Youtube,
}

/// One search result shown as a card in the "ИИ-поиск" screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// Local library track id (for local/ai candidates).
    pub track_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration: u32,
    pub source: CandidateSource,
    /// Direct URL for web candidates (YouTube).
    pub url: Option<String>,
    /// Query that should be used to search/download this candidate.
    pub query: Option<String>,
    pub score: f32,
}

impl Candidate {
    pub fn from_track(track: &Track, source: CandidateSource, score: f32) -> Self {
        Self {
            track_id: Some(track.id.clone()),
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.album.clone(),
            duration: track.duration,
            source,
            url: track.source_url.clone(),
            query: None,
            score,
        }
    }
}

/// Persistent cache (`library/ai_cache.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AiCache {
    /// track fingerprint -> categories returned by the LLM.
    pub categories: BTreeMap<String, Vec<String>>,
    /// search key -> LLM-selected local candidates.
    pub search: BTreeMap<String, Vec<Candidate>>,
    /// search query -> YouTube search queries suggested by the LLM.
    pub queries: BTreeMap<String, Vec<String>>,
}

impl AiCache {
    pub fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        storage::read_json(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), AiError> {
        storage::write_json_atomic(path, self).map_err(|err| AiError::Io(err.to_string()))
    }
}

fn track_fingerprint(track: &Track) -> String {
    format!(
        "{}|{}|{}",
        track.id,
        track.title.trim().to_lowercase(),
        track.artist.trim().to_lowercase()
    )
}

fn normalize_query(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Extract the first JSON array/object from a model reply that may be wrapped
/// in markdown fences or contain leading commentary.
pub fn extract_json(text: &str, open: char, close: char) -> Option<&str> {
    let start = text.find(open)?;
    let end = text.rfind(close)?;
    if end <= start {
        return None;
    }
    Some(&text[start..=end])
}

/// Build the chat messages asking the LLM for concrete YouTube search
/// queries matching a free-form request.
pub fn suggest_messages(query: &str, temperature: f32) -> serde_json::Value {
    let system = "Ты музыкальный эксперт и помощник поиска. По запросу пользователя \
        предложи до 6 коротких поисковых запросов для YouTube (исполнитель + название \
        трека, либо жанр/настроение/эпоха), которые помогут найти подходящую музыку. \
        Отвечай ТОЛЬКО JSON-объектом без пояснений: {\"queries\":[\"...\"]}.";
    let user = serde_json::json!({ "query": query });
    serde_json::json!({
        "temperature": temperature.clamp(0.0, 2.0),
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user.to_string()}
        ]
    })
}

/// Parse the `{"queries":[...]}` reply of the LLM.
pub fn parse_queries(text: &str) -> Result<Vec<String>, AiError> {
    let block = extract_json(text, '{', '}')
        .ok_or_else(|| AiError::InvalidResponse("в ответе нет JSON-объекта".into()))?;
    let value: serde_json::Value = serde_json::from_str(block)
        .map_err(|err| AiError::InvalidResponse(format!("не удалось разобрать запросы: {err}")))?;
    let mut out: Vec<String> = Vec::new();
    if let Some(items) = value.get("queries").and_then(serde_json::Value::as_array) {
        for item in items {
            if let Some(query) = item.as_str() {
                let trimmed = query.trim();
                if !trimmed.is_empty() && !out.iter().any(|q| q == trimmed) {
                    out.push(trimmed.to_string());
                }
            }
        }
    }
    if out.is_empty() {
        return Err(AiError::InvalidResponse(
            "модель не предложила запросов".into(),
        ));
    }
    out.truncate(6);
    Ok(out)
}

/// Build the chat messages for categorising a batch of tracks.
/// Only id, title and artist are included.
pub fn categorize_messages(tracks: &[Track], temperature: f32) -> serde_json::Value {
    let items: Vec<serde_json::Value> = tracks
        .iter()
        .map(|track| {
            serde_json::json!({
                "track_id": track.id,
                "title": track.display_title(),
                "artist": track.display_artist(),
            })
        })
        .collect();
    let system = "Ты музыкальный эксперт-категоризатор. Для каждого трека верни категории: \
        жанр (\"жанр: ...\"), настроение (\"настроение: ...\"), язык (\"язык: ...\"), \
        эпоха (\"эпоха: ...\") и при необходимости 1-2 кастомные категории. \
        Отвечай ТОЛЬКО JSON-массивом без пояснений в формате \
        [{\"track_id\":\"...\",\"categories\":[\"жанр: ...\",\"настроение: ...\"]}]. \
        Сохрани все track_id из запроса.";
    let user = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
    serde_json::json!({
        "temperature": temperature.clamp(0.0, 2.0),
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ]
    })
}

/// Parse the LLM reply into per-track categories.
pub fn parse_categories(text: &str) -> Result<Vec<Category>, AiError> {
    let block = extract_json(text, '[', ']')
        .ok_or_else(|| AiError::InvalidResponse("в ответе нет JSON-массива".into()))?;
    let categories: Vec<Category> = serde_json::from_str(block).map_err(|err| {
        AiError::InvalidResponse(format!("не удалось разобрать категории: {err}"))
    })?;
    Ok(categories)
}

/// Build the chat messages for selecting relevant local tracks.
pub fn selection_messages(query: &str, catalog: &[Track], temperature: f32) -> serde_json::Value {
    let items: Vec<serde_json::Value> = catalog
        .iter()
        .map(|track| {
            serde_json::json!({
                "id": track.id,
                "title": track.display_title(),
                "artist": track.display_artist(),
            })
        })
        .collect();
    let system = "Ты помощник музыкального поиска. По запросу пользователя выбери подходящие \
        треки из каталога. Отвечай ТОЛЬКО JSON-объектом без пояснений: \
        {\"track_ids\":[\"...\"],\"youtube_query\":\"...\"}. \
        В track_ids укажи не более 5 id из каталога (пустой массив, если подходящих нет). \
        В youtube_query напиши короткий поисковый запрос для YouTube.";
    let user = serde_json::json!({ "query": query, "catalog": items });
    serde_json::json!({
        "temperature": temperature.clamp(0.0, 2.0),
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user.to_string()}
        ]
    })
}

/// Result of the LLM selection step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    pub track_ids: Vec<String>,
    pub youtube_query: Option<String>,
}

pub fn parse_selection(text: &str) -> Result<Selection, AiError> {
    let block = extract_json(text, '{', '}')
        .ok_or_else(|| AiError::InvalidResponse("в ответе нет JSON-объекта".into()))?;
    let value: serde_json::Value = serde_json::from_str(block)
        .map_err(|err| AiError::InvalidResponse(format!("не удалось разобрать выбор: {err}")))?;
    let track_ids = value
        .get("track_ids")
        .and_then(serde_json::Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let youtube_query = value
        .get("youtube_query")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_string);
    Ok(Selection {
        track_ids,
        youtube_query,
    })
}

const BALANCE_KEYWORDS: &[&str] = &[
    "insufficient balance",
    "insufficient_balance",
    "insufficient quota",
    "insufficient_quota",
    "balance",
    "quota",
    "billing",
    "credit",
    "баланс",
    "пополнит",
    "закончил",
    "credits",
];

/// Classify a non-success HTTP response.
pub fn classify_http_error(status: u16, body: &str) -> AiError {
    let lower = body.to_lowercase();
    let snippet: String = body.trim().chars().take(240).collect();
    if status == 402 || (status != 401 && BALANCE_KEYWORDS.iter().any(|k| lower.contains(k))) {
        return AiError::InsufficientBalance { message: snippet };
    }
    if status == 401 || status == 403 {
        return AiError::Unauthorized { message: snippet };
    }
    AiError::InvalidResponse(format!("HTTP {status}: {snippet}"))
}

/// Blocking OpenAI-compatible AI client.
pub struct AiClient {
    base_url: String,
    api_key: String,
    needs_key: bool,
    model: String,
    temperature: f32,
    batch_size: usize,
    timeout: Duration,
    max_retries: u32,
    rate_limit: Duration,
    client: reqwest::blocking::Client,
    cache_path: PathBuf,
    pub cache: AiCache,
    last_request: Option<Instant>,
}

impl fmt::Debug for AiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiClient")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("cache_path", &self.cache_path)
            .finish_non_exhaustive()
    }
}

impl AiClient {
    /// Create a client from `[ai]` config; the cache lives next to
    /// `categories.json` in the library directory.
    pub fn new(config: &AiConfig, cache_path: &Path) -> Result<Self, AiError> {
        let base_url = config.effective_base_url();
        crate::config::validate_ai_base_url(&base_url).map_err(AiError::InvalidConfig)?;
        let client = crate::http::blocking_client(Duration::from_secs(config.timeout_secs.max(5)))
            .map_err(AiError::Network)?;
        let cache = AiCache::load(cache_path);
        Ok(Self {
            base_url,
            api_key: config.resolved_api_key(),
            needs_key: config.provider_needs_key(),
            model: config.effective_model(),
            temperature: config.clamped_temperature(),
            batch_size: config.clamped_batch_size(),
            timeout: Duration::from_secs(config.timeout_secs.max(5)),
            max_retries: config.max_retries.min(6),
            rate_limit: Duration::from_millis(config.rate_limit_ms.min(60_000)),
            client,
            cache_path: cache_path.to_path_buf(),
            cache,
            last_request: None,
        })
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn has_key(&self) -> bool {
        !self.api_key.is_empty() || !self.needs_key
    }

    /// Human-readable endpoint for logs/UI (never includes the key).
    pub fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    /// Check that the endpoint is reachable and the key is accepted.
    /// Uses `GET {base_url}/models`; Ollama works without a key.
    pub fn check_connection(&mut self, needs_key: bool) -> Result<String, AiError> {
        if needs_key && self.api_key.is_empty() {
            return Err(AiError::MissingKey);
        }
        let url = format!("{}/models", self.base_url);
        self.throttle();
        let mut request = self.client.get(&url).timeout(self.timeout);
        if !self.api_key.is_empty() {
            request = request.bearer_auth(&self.api_key);
        }
        let response = request
            .send()
            .map_err(|err| AiError::Network(err.to_string()))?;
        let status = response.status();
        let text = response.text().unwrap_or_default();
        if status.is_success() {
            let count = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("data").and_then(|d| d.as_array()).map(Vec::len))
                .unwrap_or(0);
            if count > 0 {
                Ok(format!("Соединение установлено, моделей доступно: {count}"))
            } else {
                Ok("Соединение установлено".to_string())
            }
        } else {
            Err(classify_http_error(status.as_u16(), &text))
        }
    }

    fn save_cache(&self) {
        if let Err(err) = self.cache.save(&self.cache_path) {
            log_cache_error(&err);
        }
    }

    fn throttle(&mut self) {
        if let Some(last) = self.last_request {
            let elapsed = last.elapsed();
            if elapsed < self.rate_limit {
                std::thread::sleep(self.rate_limit - elapsed);
            }
        }
        self.last_request = Some(Instant::now());
    }

    /// Send one chat completion request with retry/backoff and rate limiting.
    fn complete(&mut self, payload: &serde_json::Value) -> Result<String, AiError> {
        if self.needs_key && self.api_key.is_empty() {
            return Err(AiError::MissingKey);
        }
        let url = format!("{}/chat/completions", self.base_url);
        let mut body = payload.clone();
        if let Some(map) = body.as_object_mut() {
            map.insert(
                "model".into(),
                serde_json::Value::String(self.model.clone()),
            );
        }
        let mut attempt = 0u32;
        loop {
            self.throttle();
            let mut request = self.client.post(&url).timeout(self.timeout).json(&body);
            if !self.api_key.is_empty() {
                request = request.bearer_auth(&self.api_key);
            }
            let response = request.send();
            let retryable: Result<String, AiError> = match response {
                Ok(response) => {
                    let status = response.status();
                    let text = response.text().unwrap_or_default();
                    if status.is_success() {
                        extract_content(&text)
                    } else {
                        let error = classify_http_error(status.as_u16(), &text);
                        if status.as_u16() == 429 && !error.is_balance() {
                            Err(AiError::Network(format!(
                                "провайдер ограничил частоту запросов (HTTP 429): {}",
                                text.chars().take(120).collect::<String>()
                            )))
                        } else {
                            Err(error)
                        }
                    }
                }
                Err(err) => Err(AiError::Network(err.to_string())),
            };
            match retryable {
                Ok(content) => return Ok(content),
                Err(err) => {
                    let can_retry =
                        matches!(err, AiError::Network(_)) && attempt < self.max_retries;
                    if !can_retry {
                        return Err(err);
                    }
                    let backoff =
                        Duration::from_millis(500u64.saturating_mul(1u64 << attempt.min(5)));
                    std::thread::sleep(backoff.min(Duration::from_secs(8)));
                    attempt += 1;
                }
            }
        }
    }

    /// Categorise tracks in batches of 20–50. Results already present in the
    /// cache are reused (incremental). If a single batch fails with a
    /// non-fatal error the affected tracks get an empty category list; fatal
    /// key errors are returned to the caller.
    pub fn categorize_tracks(&mut self, tracks: &[Track]) -> Result<Vec<Category>, AiError> {
        if tracks.is_empty() {
            return Ok(Vec::new());
        }
        if self.api_key.is_empty() {
            return Err(AiError::MissingKey);
        }
        let mut results: Vec<Option<Category>> = vec![None; tracks.len()];
        let mut pending: Vec<usize> = Vec::new();
        for (index, track) in tracks.iter().enumerate() {
            let key = track_fingerprint(track);
            if let Some(cached) = self.cache.categories.get(&key) {
                if !cached.is_empty() {
                    results[index] = Some(Category {
                        track_id: track.id.clone(),
                        categories: cached.clone(),
                    });
                    continue;
                }
            }
            pending.push(index);
        }

        let batch_size = self.batch_size.clamp(20, 50);
        let mut last_error: Option<AiError> = None;
        let mut succeeded_batches = 0usize;
        let mut failed_batches = 0usize;
        for chunk in pending.chunks(batch_size) {
            let batch: Vec<&Track> = chunk.iter().map(|&i| &tracks[i]).collect();
            let payload = categorize_messages_ref(&batch, self.temperature);
            let reply = self.complete(&payload);
            let content = match reply {
                Ok(content) => content,
                Err(err) if err.is_fatal() => {
                    self.save_cache();
                    return Err(err);
                }
                Err(err) => {
                    last_error = Some(err);
                    failed_batches += 1;
                    for &index in chunk {
                        results[index] = Some(Category {
                            track_id: tracks[index].id.clone(),
                            categories: Vec::new(),
                        });
                    }
                    continue;
                }
            };
            match parse_categories(&content) {
                Ok(parsed) => {
                    let mut by_id: BTreeMap<String, Vec<String>> = BTreeMap::new();
                    for category in parsed {
                        by_id.insert(category.track_id.clone(), category.categories);
                    }
                    for &index in chunk {
                        let track = &tracks[index];
                        let categories = by_id
                            .get(&track.id)
                            .map(|cats| {
                                cats.iter()
                                    .map(|c| c.trim().to_string())
                                    .filter(|c| !c.is_empty())
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        if !categories.is_empty() {
                            self.cache
                                .categories
                                .insert(track_fingerprint(track), categories.clone());
                        }
                        results[index] = Some(Category {
                            track_id: track.id.clone(),
                            categories,
                        });
                    }
                    succeeded_batches += 1;
                }
                Err(err) => {
                    last_error = Some(err);
                    failed_batches += 1;
                    for &index in chunk {
                        results[index] = Some(Category {
                            track_id: tracks[index].id.clone(),
                            categories: Vec::new(),
                        });
                    }
                }
            }
        }
        self.save_cache();
        if failed_batches > 0 && succeeded_batches == 0 {
            if let Some(err) = last_error {
                return Err(err);
            }
        }
        Ok(results
            .into_iter()
            .enumerate()
            .map(|(index, category)| {
                category.unwrap_or_else(|| Category {
                    track_id: tracks[index].id.clone(),
                    categories: Vec::new(),
                })
            })
            .collect())
    }

    /// Drop cached categorisation results so the next run re-queries the LLM.
    pub fn clear_category_cache(&mut self) {
        self.cache.categories.clear();
        self.save_cache();
    }

    /// Local fuzzy matches for `query`, best first.
    pub fn local_candidates(library: &Index, query: &str, limit: usize) -> Vec<Candidate> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(i32, &Track)> = library
            .tracks()
            .iter()
            .filter_map(|track| track_match_score(track, query).map(|score| (score, track)))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        scored
            .into_iter()
            .take(limit)
            .map(|(score, track)| {
                Candidate::from_track(track, CandidateSource::Local, score as f32)
            })
            .collect()
    }

    /// Ask the LLM to turn a free-form request ("грустный русский рок 90-х")
    /// into concrete YouTube search queries. Nothing from the local library is
    /// sent: only the user's request text goes to the provider.
    pub fn suggest_queries(&mut self, query: &str) -> Result<Vec<String>, AiError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let cache_key = normalize_query(query);
        if let Some(cached) = self.cache.queries.get(&cache_key) {
            return Ok(cached.clone());
        }
        let payload = suggest_messages(query, self.temperature);
        let content = self.complete(&payload)?;
        let queries = parse_queries(&content)?;
        self.cache.queries.insert(cache_key, queries.clone());
        self.save_cache();
        Ok(queries)
    }

    /// AI search: local fuzzy search first; when there are few local matches,
    /// ask the LLM to pick relevant tracks from the catalogue (id + title +
    /// artist only). Returns local + AI candidates (may be empty — the caller
    /// then offers a yt-dlp YouTube search).
    pub fn ai_search(&mut self, query: &str, library: &Index) -> Result<Vec<Candidate>, AiError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let local = Self::local_candidates(library, query, 8);
        let strong_local = local.iter().filter(|c| c.score >= 14.0).count();
        if strong_local >= 3 {
            return Ok(local);
        }
        if self.api_key.is_empty() {
            return if local.is_empty() {
                Err(AiError::MissingKey)
            } else {
                Ok(local)
            };
        }
        let cache_key = format!("{}#{}", normalize_query(query), library.len());
        let ai_candidates: Vec<Candidate> = if let Some(cached) = self.cache.search.get(&cache_key)
        {
            cached.clone()
        } else {
            // Limit the catalogue size so the prompt stays small.
            let catalog: Vec<Track> = library.tracks().iter().take(200).cloned().collect();
            let payload = selection_messages(query, &catalog, self.temperature);
            let content = match self.complete(&payload) {
                Ok(content) => content,
                Err(err) if err.is_fatal() => return Err(err),
                Err(_) => return Ok(local),
            };
            let selection = parse_selection(&content)?;
            let mut picked = Vec::new();
            for id in &selection.track_ids {
                if let Some(track) = library.find(id) {
                    picked.push(Candidate::from_track(track, CandidateSource::Ai, 100.0));
                }
            }
            self.cache.search.insert(cache_key, picked.clone());
            self.save_cache();
            picked
        };
        let mut merged: Vec<Candidate> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for candidate in ai_candidates.into_iter().chain(local) {
            if let Some(id) = &candidate.track_id {
                if !seen.insert(id.clone()) {
                    continue;
                }
            }
            merged.push(candidate);
        }
        merged.truncate(8);
        Ok(merged)
    }
}

fn log_cache_error(_err: &AiError) {}

/// Same as [`categorize_messages`] but takes references.
fn categorize_messages_ref(tracks: &[&Track], temperature: f32) -> serde_json::Value {
    let owned: Vec<Track> = tracks.iter().map(|t| (*t).clone()).collect();
    categorize_messages(&owned, temperature)
}

/// Extract `choices[0].message.content` from a completion response.
pub fn extract_content(body: &str) -> Result<String, AiError> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|err| AiError::InvalidResponse(format!("ответ не JSON: {err}")))?;
    let content = value
        .get("choices")
        .and_then(serde_json::Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            AiError::InvalidResponse("в ответе нет choices[0].message.content".into())
        })?;
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(AiError::InvalidResponse("пустой ответ модели".into()));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration: 180,
            path: format!("audio/{id}.m4a"),
            cover_path: None,
            added_at: 1,
            tg_msg_id: 0,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        }
    }

    #[test]
    fn parses_suggested_queries_and_dedupes() {
        let reply = "```json\n{\"queries\":[\"Aphex Twin - Windowlicker\",\"Aphex Twin ambient\",\"Aphex Twin - Windowlicker\",\"  \"]}\n```";
        let queries = parse_queries(reply).expect("parse");
        assert_eq!(
            queries,
            vec!["Aphex Twin - Windowlicker", "Aphex Twin ambient"]
        );
        assert!(parse_queries("{\"queries\":[]}").is_err());
        assert!(parse_queries("no json").is_err());
        let payload = suggest_messages("грустный рок", 0.2);
        assert!((payload["temperature"].as_f64().unwrap_or(0.0) - 0.2).abs() < 1e-6);
        assert!(payload["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("YouTube"));
    }

    #[test]
    fn extracts_json_from_fenced_reply() {
        let reply =
            "Вот результат:\n```json\n[{\"track_id\":\"a\",\"categories\":[\"жанр: Rock\"]}]\n```";
        let parsed = parse_categories(reply).expect("parse");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].track_id, "a");
        assert_eq!(parsed[0].categories, ["жанр: Rock"]);
        assert!(parse_categories("no json here").is_err());
        assert_eq!(extract_json("[1,2]", '[', ']'), Some("[1,2]"));
    }

    #[test]
    fn categorize_prompt_contains_only_id_title_artist() {
        let tracks = vec![track("t1", "Song", "Artist")];
        let payload = categorize_messages(&tracks, 0.2);
        let user = payload["messages"][1]["content"].as_str().expect("user");
        assert!(user.contains("\"track_id\":\"t1\""));
        assert!(user.contains("\"title\":\"Song\""));
        assert!(user.contains("\"artist\":\"Artist\""));
        assert!(!user.contains("audio/"));
        assert!(!user.contains("path"));
        let temperature = payload["temperature"].as_f64().expect("temperature");
        assert!((temperature - 0.2).abs() < 1e-6);
    }

    #[test]
    fn parses_selection_and_handles_missing_fields() {
        let sel = parse_selection(
            "{\"track_ids\":[\"a\",\"b\",\"a\"],\"youtube_query\":\" Artist - Song \"}",
        )
        .expect("parse");
        assert_eq!(sel.track_ids, ["a", "b", "a"]);
        assert_eq!(sel.youtube_query.as_deref(), Some("Artist - Song"));
        let empty = parse_selection("{\"track_ids\":[]}").expect("parse");
        assert!(empty.track_ids.is_empty());
        assert_eq!(empty.youtube_query, None);
        assert!(parse_selection("oops").is_err());
    }

    #[test]
    fn classifies_balance_and_auth_errors() {
        let balance = classify_http_error(402, "Payment Required");
        assert!(balance.is_balance());
        assert!(balance.to_string().contains("баланс закончился"));
        let quota = classify_http_error(429, r#"{"error":"insufficient_quota: check billing"}"#);
        assert!(quota.is_balance());
        let unauthorized = classify_http_error(401, "invalid api key");
        assert!(matches!(unauthorized, AiError::Unauthorized { .. }));
        assert_eq!(
            unauthorized.key_status(),
            Some("неверный или отозванный ключ")
        );
        assert_eq!(balance.key_status(), Some("баланс закончился"));
        let other = classify_http_error(500, "boom");
        assert!(matches!(other, AiError::InvalidResponse(_)));
    }

    #[test]
    fn extracts_completion_content() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"[]"}}]}"#;
        assert_eq!(extract_content(body).expect("content"), "[]");
        assert!(extract_content(r#"{"choices":[]}"#).is_err());
        assert!(extract_content("not json").is_err());
        assert!(extract_content(r#"{"choices":[{"message":{"content":"  "}}]}"#).is_err());
    }

    #[test]
    fn missing_key_is_reported_before_network() {
        let dir = std::env::temp_dir().join(format!("minispot-ai-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut client =
            AiClient::new(&AiConfig::default(), &dir.join("ai_cache.json")).expect("client");
        let err = client
            .categorize_tracks(&[track("t1", "Song", "Artist")])
            .expect_err("no key");
        assert_eq!(err, AiError::MissingKey);
        let err = client
            .ai_search("song", &Index::default())
            .expect_err("no key and no local matches");
        assert_eq!(err, AiError::MissingKey);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_candidates_rank_fuzzy_matches() {
        let mut index = Index::default();
        index.upsert(track("t1", "Windowlicker", "Aphex Twin"));
        index.upsert(track("t2", "Sudno", "Molchat Doma"));
        index.upsert(track("t3", "Window", "Other"));
        let found = AiClient::local_candidates(&index, "aphex window", 5);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].track_id.as_deref(), Some("t1"));
        let found = AiClient::local_candidates(&index, "window", 5);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|c| c.source == CandidateSource::Local));
        assert!(AiClient::local_candidates(&index, "   ", 5).is_empty());
    }

    #[test]
    fn search_returns_strong_local_matches_without_llm() {
        let dir = std::env::temp_dir().join(format!("minispot-ai2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut index = Index::default();
        index.upsert(track("t1", "Windowlicker", "Aphex Twin"));
        index.upsert(track("t2", "Windowlicker (Remix)", "Aphex Twin"));
        index.upsert(track("t3", "Xtal", "Aphex Twin"));
        let config = AiConfig {
            api_key: "unused-for-local-search".into(),
            ..AiConfig::default()
        };
        let mut client = AiClient::new(&config, &dir.join("ai_cache.json")).expect("client");
        // "aphex" matches all three artist fields strongly, so no LLM call is
        // made even though the key is fake.
        let found = client.ai_search("aphex", &index).expect("local");
        assert!(found.len() >= 3);
        assert!(found.iter().all(|c| c.source == CandidateSource::Local));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
