use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use grammers_client::media::Media;
use grammers_client::sender::{ConnectionParams, SenderPool};
use grammers_client::tl;
use grammers_client::{Client, SignInError};
use grammers_session::types::{PeerId, PeerRef};
use minispot_core::{unix_now, Index, Track};
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::config::Paths;
use crate::dedup::{
    audio_extension, is_audio_document, sanitize_stem, sha256_file, split_artist_title, SyncState,
};
use crate::metadata::{extract_metadata, ExtractedMetadata};
use crate::session::FileSession;

/// Statistics for one sync pass.
#[derive(Debug, Default, Clone)]
pub struct SyncStats {
    pub scanned: usize,
    pub added: usize,
    pub existing: usize,
    pub duplicates: usize,
    pub failed: usize,
}

/// Spawn the grammers sender pool and return a connected client handle.
pub fn spawn_client(
    api_id: i32,
    proxy: Option<String>,
    session: Arc<FileSession>,
) -> (Client, JoinHandle<()>) {
    let params = ConnectionParams {
        proxy_url: proxy,
        ..Default::default()
    };
    let SenderPool { runner, handle, .. } = SenderPool::with_configuration(session, api_id, params);
    let client = Client::new(handle);
    let runner_task = tokio::spawn(runner.run());
    (client, runner_task)
}

fn prompt_line(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush().ok();
    let mut line = String::new();
    let read = io::stdin()
        .read_line(&mut line)
        .context("не удалось прочитать ответ из stdin")?;
    if read == 0 {
        bail!("ввод закрыт (нет данных для интерактивной авторизации)");
    }
    Ok(line.trim().to_string())
}

/// Make sure the session belongs to an authorised user account. If not, run
/// the phone -> code -> 2FA flow (the account is always a user, never a bot).
pub async fn ensure_authorized(client: &Client, api_hash: &str) -> Result<()> {
    if client
        .is_authorized()
        .await
        .context("проверка авторизации")?
    {
        info!("сессия уже авторизована");
        return Ok(());
    }

    println!("\nТребуется вход в Telegram (пользовательский аккаунт, не бот).");
    let phone = prompt_line("Номер телефона в международном формате (+79991234567): ")?;
    if phone.is_empty() {
        bail!("номер телефона не введён");
    }
    let token = client
        .request_login_code(&phone, api_hash)
        .await
        .context("не удалось запросить код подтверждения")?;
    let code = prompt_line("Код из Telegram: ")?;
    if code.is_empty() {
        bail!("код не введён");
    }

    match client.sign_in(&token, &code).await {
        Ok(_) => {}
        Err(SignInError::PasswordRequired(password_token)) => {
            let hint = password_token.hint().unwrap_or("без подсказки");
            let prompt = format!("Пароль двухфакторной аутентификации (подсказка: {hint}): ");
            let password = if std::io::stdin().is_terminal() {
                rpassword::prompt_password(prompt).context("не удалось прочитать пароль 2FA")?
            } else {
                prompt_line(&prompt)?
            };
            client
                .check_password(password_token, password.trim())
                .await
                .context("неверный пароль 2FA")?;
        }
        Err(SignInError::InvalidCode) => bail!("неверный код подтверждения"),
        Err(SignInError::SignUpRequired) => {
            bail!("аккаунт не зарегистрирован в Telegram; войдите в него в официальном клиенте")
        }
        Err(other) => return Err(anyhow!("ошибка входа: {other}")),
    }

    if !client
        .is_authorized()
        .await
        .context("повторная проверка авторизации")?
    {
        bail!("вход не завершён: сессия всё ещё не авторизована");
    }
    if let Ok(me) = client.get_me().await {
        let name = me.first_name().unwrap_or("без имени");
        let username = me
            .username()
            .map(|u| format!(" (@{u})"))
            .unwrap_or_default();
        info!("вход выполнен: {name}{username}");
    }
    Ok(())
}

fn peer_id_from_chat(chat: &tl::enums::Chat) -> Option<PeerId> {
    use tl::enums::Chat;
    match chat {
        Chat::Channel(_) | Chat::ChannelForbidden(_) => PeerId::channel(chat.id()),
        Chat::Chat(_) | Chat::Forbidden(_) => PeerId::chat(chat.id()),
        _ => None,
    }
}

/// Resolve a public `@username`/`t.me/...` link or a private invite link to a
/// peer reference. Private invite links join the channel if the account is not
/// a member yet (the invite is single-use-safe: Telegram returns the chat for
/// existing members).
pub async fn resolve_channel(client: &Client, channel: &str) -> Result<PeerRef> {
    let channel = channel.trim();
    if channel.is_empty() {
        bail!("канал не указан");
    }

    if let Some(hash) = Client::parse_invite_link(channel) {
        let invite = client
            .invoke(&tl::functions::messages::CheckChatInvite { hash })
            .await
            .context("не удалось проверить приглашение в канал")?;
        let peer = match invite {
            tl::enums::ChatInvite::Already(already) => {
                peer_from_chat(client, &already.chat).await?
            }
            tl::enums::ChatInvite::Peek(peek) => peer_from_chat(client, &peek.chat).await?,
            tl::enums::ChatInvite::Invite(info) => {
                info!(
                    "подключаемся к каналу «{}» по приглашению ({} участников)",
                    info.title, info.participants_count
                );
                let joined = client
                    .accept_invite_link(channel)
                    .await
                    .context("не удалось вступить в канал по приглашению")?
                    .ok_or_else(|| {
                        anyhow!(
                            "канал требует одобрения заявки на вступление — подайте заявку вручную в Telegram"
                        )
                    })?;
                joined
                    .to_ref()
                    .await
                    .map_err(|err| anyhow!("не удалось получить ссылку на канал: {err}"))?
                    .ok_or_else(|| {
                        anyhow!("не удалось получить доступ к каналу после вступления")
                    })?
            }
        };
        Ok(peer)
    } else {
        let username = public_channel_username(channel)?;
        let peer = client
            .resolve_username(&username)
            .await
            .with_context(|| format!("не удалось найти канал @{username}"))?
            .ok_or_else(|| anyhow!("канал @{username} не найден"))?;
        peer.to_ref()
            .await
            .map_err(|err| anyhow!("не удалось получить ссылку на канал: {err}"))?
            .ok_or_else(|| anyhow!("нет доступа к каналу @{username}"))
    }
}

async fn peer_from_chat(client: &Client, chat: &tl::enums::Chat) -> Result<PeerRef> {
    let id = peer_id_from_chat(chat)
        .ok_or_else(|| anyhow!("приглашение ведёт не в канал и не в группу"))?;
    let peer = client
        .resolve_peer(id.to_ambient_ref())
        .await
        .context("не удалось получить данные канала")?;
    peer.to_ref()
        .await
        .map_err(|err| anyhow!("не удалось получить ссылку на канал: {err}"))?
        .ok_or_else(|| anyhow!("нет доступа к каналу"))
}

fn public_channel_username(input: &str) -> Result<String> {
    let mut value = input.trim();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = value.strip_prefix(prefix) {
            value = rest;
            break;
        }
    }
    for host in ["t.me/", "telegram.me/", "telegram.dog/"] {
        if let Some(rest) = value.strip_prefix(host) {
            value = rest;
            break;
        }
    }
    let value = value.trim_start_matches('@').trim_matches('/');
    if value.is_empty() || value.contains('/') || value.contains('+') {
        bail!("не удалось разобрать ссылку/имя канала: {input}");
    }
    Ok(value.to_string())
}

/// Remove `*.part` files left behind by an interrupted download. Downloads are
/// single-writer (one session file), so any leftover part file is stale.
fn cleanup_stale_parts(audio_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(audio_dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') && name.ends_with(".part") && fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

fn clean_owned(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// One complete sync pass over the latest `scan_limit` channel messages.
pub async fn sync_library(client: &Client, peer: PeerRef, paths: &Paths) -> Result<SyncStats> {
    let root = &paths.library_dir;
    let audio_dir = root.join("audio");
    let covers_dir = root.join("covers");
    fs::create_dir_all(&audio_dir)
        .with_context(|| format!("не удалось создать {}", audio_dir.display()))?;
    fs::create_dir_all(&covers_dir)
        .with_context(|| format!("не удалось создать {}", covers_dir.display()))?;
    let cleaned = cleanup_stale_parts(&audio_dir);
    if cleaned > 0 {
        info!("удалено незавершённых загрузок: {cleaned}");
    }

    let index_path = root.join("index.json");
    let index_existed = index_path.exists();
    let mut index = if index_existed {
        Index::load(&index_path)?
    } else {
        Index::default()
    };
    let state_path = root.join(".sync_state.json");
    let mut state = SyncState::load(&state_path)?;
    if state.is_empty() && !index.is_empty() {
        info!("восстанавливаем хеши существующей библиотеки…");
        state.rebuild_from_index(root, &index)?;
        state.save(&state_path)?;
    }

    let mut stats = SyncStats::default();
    info!(
        "в библиотеке уже {} треков ({} известных хешей), просматриваем до {} сообщений",
        index.len(),
        state.tracked_hashes(),
        paths.scan_limit
    );
    let mut index_dirty = !index_existed;
    let mut state_dirty = false;
    let mut messages = client.iter_messages(peer).limit(paths.scan_limit);

    loop {
        let message = match messages.next().await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(err) => {
                warn!("ошибка чтения сообщений канала: {err}");
                stats.failed += 1;
                break;
            }
        };
        stats.scanned += 1;

        let Some(Media::Document(document)) = message.media() else {
            continue;
        };
        let mime = document.mime_type().unwrap_or("").to_string();
        let file_name = document.name().unwrap_or("").to_string();
        if !is_audio_document(&mime, &file_name) {
            continue;
        }

        let msg_id = i64::from(message.id());
        if let Some(existing) = index.find_by_msg_id(msg_id) {
            let existing_id = existing.id.clone();
            let existing_path = root.join(&existing.path);
            if existing_path.is_file() {
                stats.existing += 1;
                continue;
            }
            // The file vanished (manual cleanup / interrupted move): forget the
            // stale entry and download it again.
            warn!("файл трека {existing_id} отсутствует, перекачиваем сообщение {msg_id}");
            index.tracks_mut().retain(|track| track.tg_msg_id != msg_id);
            state.remove_track(&existing_id);
            index_dirty = true;
            state_dirty = true;
        }
        if state.is_skipped_msg(msg_id) {
            continue;
        }

        let Some(extension) = audio_extension(&mime, &file_name) else {
            warn!("пропускаем сообщение {msg_id}: неизвестный аудиоформат ({mime})");
            continue;
        };
        let original_stem = Path::new(&file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("track")
            .to_string();
        let id = format!("tg_{msg_id}");
        let file_stem = sanitize_stem(&original_stem);
        let rel_path = format!("audio/{id}_{file_stem}.{extension}");
        let dest = root.join(&rel_path);
        let tmp = audio_dir.join(format!(".{id}_{file_stem}.{extension}.part"));

        let title_hint = clean_owned(document.audio_title());
        let artist_hint = clean_owned(document.performer());
        let duration_hint = document.duration().unwrap_or(0.0).max(0.0).round() as u32;

        let media = Media::Document(document);
        if let Err(err) = client.download_media(&media, &tmp).await {
            let _ = fs::remove_file(&tmp);
            warn!("не удалось скачать сообщение {msg_id}: {err}");
            stats.failed += 1;
            continue;
        }

        let hash = match sha256_file(&tmp) {
            Ok(hash) => hash,
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                warn!("не удалось посчитать хеш сообщения {msg_id}: {err:#}");
                stats.failed += 1;
                continue;
            }
        };
        if state.knows_hash(&hash) {
            let _ = fs::remove_file(&tmp);
            state.skip_msg(msg_id);
            state_dirty = true;
            stats.duplicates += 1;
            info!("пропускаем дубликат по хешу: сообщение {msg_id} ({file_name})");
            continue;
        }

        if let Err(err) = fs::rename(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            warn!("не удалось переместить файл сообщения {msg_id}: {err}");
            stats.failed += 1;
            continue;
        }

        let metadata = match extract_metadata(&dest) {
            Ok(meta) => meta,
            Err(err) => {
                warn!("не удалось прочитать теги {}: {err:#}", dest.display());
                ExtractedMetadata::default()
            }
        };
        let cover_path = match &metadata.cover {
            Some(cover) => {
                let rel = format!("covers/{id}.{}", cover.extension);
                match fs::write(root.join(&rel), &cover.bytes) {
                    Ok(()) => Some(rel),
                    Err(err) => {
                        warn!("не удалось сохранить обложку для {id}: {err}");
                        None
                    }
                }
            }
            None => None,
        };

        let (split_artist, split_title) = split_artist_title(&original_stem);
        let title = metadata
            .title
            .or(title_hint)
            .or(split_title)
            .unwrap_or_else(|| format!("Трек {msg_id}"));
        let artist = metadata
            .artist
            .or(artist_hint)
            .or(split_artist)
            .unwrap_or_else(|| "Неизвестный исполнитель".to_string());
        let duration = if metadata.duration_secs > 0 {
            metadata.duration_secs
        } else {
            duration_hint
        };

        let track = Track {
            id: id.clone(),
            title: title.clone(),
            artist: artist.clone(),
            album: metadata.album,
            duration,
            path: rel_path,
            cover_path,
            added_at: unix_now(),
            tg_msg_id: msg_id,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        };
        index.upsert(track);
        state.record_hash(&hash, &id);
        stats.added += 1;
        info!("+ {artist} — {title} (сообщение {msg_id}, {duration} c)");

        // Persist after every track so an interrupted sync loses at most one file.
        index.save(&index_path)?;
        state.save(&state_path)?;
        index_dirty = false;
        state_dirty = false;
    }

    if index_dirty {
        index.save(&index_path)?;
    }
    if state_dirty {
        state.save(&state_path)?;
    }

    info!(
        "синхронизация завершена: просмотрено {}, новых {}, уже было {}, дубликатов {}, ошибок {}",
        stats.scanned, stats.added, stats.existing, stats.duplicates, stats.failed
    );
    Ok(stats)
}

/// Wait for the next daemon tick or Ctrl-C. Returns `true` when shutdown was
/// requested.
pub async fn wait_for_tick(interval: Duration) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(interval) => false,
        _ = tokio::signal::ctrl_c() => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_public_channel_links() {
        assert_eq!(public_channel_username("@music").expect("user"), "music");
        assert_eq!(
            public_channel_username("https://t.me/music_channel").expect("url"),
            "music_channel"
        );
        assert_eq!(
            public_channel_username("t.me/music_channel/").expect("short url"),
            "music_channel"
        );
        assert!(public_channel_username("https://t.me/+invite").is_err());
        assert!(public_channel_username("").is_err());
    }

    #[test]
    fn removes_only_stale_part_files() {
        let dir = std::env::temp_dir().join(format!("minispot-sync-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        fs::write(dir.join(".track.mp3.part"), b"partial").expect("part file");
        fs::write(dir.join("track.mp3"), b"complete").expect("complete file");
        fs::write(dir.join("notes.part"), b"not hidden").expect("plain file");

        assert_eq!(cleanup_stale_parts(&dir), 1);
        assert!(!dir.join(".track.mp3.part").exists());
        assert!(dir.join("track.mp3").exists());
        assert!(dir.join("notes.part").exists());
        assert_eq!(cleanup_stale_parts(&dir.join("missing")), 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
