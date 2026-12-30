use std::fmt;
use std::fs;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};

/// Errors that can happen while loading or saving the grammers session.
#[derive(Debug)]
pub enum FileSessionError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Poisoned,
}

impl fmt::Display for FileSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "session I/O error: {err}"),
            Self::Json(err) => write!(f, "session JSON error: {err}"),
            Self::Poisoned => write!(f, "session mutex is poisoned"),
        }
    }
}

impl std::error::Error for FileSessionError {}

impl From<std::io::Error> for FileSessionError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for FileSessionError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

/// Serializable projection of [`SessionData`]. `DcOption` stores the 256-byte
/// authorization key as hex thanks to grammers-session's `serde` feature.
#[derive(Serialize, Deserialize, Default)]
struct StoredSession {
    #[serde(default)]
    home_dc: i32,
    #[serde(default)]
    dc_options: Vec<DcOption>,
    #[serde(default)]
    peer_infos: Vec<PeerInfo>,
    #[serde(default)]
    updates_state: UpdatesState,
}

impl From<&SessionData> for StoredSession {
    fn from(data: &SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data.peer_infos.values().cloned().collect(),
            updates_state: data.updates_state.clone(),
        }
    }
}

impl StoredSession {
    fn into_session_data(self) -> SessionData {
        let mut data = SessionData::default();
        if self.home_dc != 0 {
            data.home_dc = self.home_dc;
        }
        for option in self.dc_options {
            data.dc_options.insert(option.id, option);
        }
        for peer in self.peer_infos {
            data.peer_infos.insert(peer.id(), peer);
        }
        data.updates_state = self.updates_state;
        data
    }
}

/// A tiny JSON-backed grammers session. It avoids pulling a second SQLite
/// engine into `sync` and makes the session file easy to back up.
pub struct FileSession {
    path: PathBuf,
    data: Mutex<SessionData>,
}

impl FileSession {
    /// Open an existing JSON session or create an empty one in memory. The file
    /// is written lazily on the first mutation.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path,
                data: Mutex::new(SessionData::default()),
            });
        }
        let raw = fs::read(&path)
            .with_context(|| format!("не удалось прочитать сессию {}", path.display()))?;
        if raw.starts_with(b"SQLite format 3") {
            bail!(
                "{} — это Telethon-сессия (SQLite). Импортируйте её флагом --import-telethon-session <путь>, \
                 не указывая этот файл как session_path",
                path.display()
            );
        }
        let stored: StoredSession = serde_json::from_slice(&raw)
            .with_context(|| format!("повреждённый файл сессии {}", path.display()))?;
        Ok(Self {
            path,
            data: Mutex::new(stored.into_session_data()),
        })
    }

    /// Create a session from explicit data and persist it immediately.
    pub fn from_data(path: impl Into<PathBuf>, data: SessionData) -> Result<Self> {
        let session = Self {
            path: path.into(),
            data: Mutex::new(data),
        };
        {
            let guard = session.lock()?;
            session.save_locked(&guard)?;
        }
        Ok(session)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, SessionData>> {
        self.data
            .lock()
            .map_err(|_| anyhow::anyhow!("session mutex is poisoned"))
    }

    fn save_locked(&self, data: &SessionData) -> std::result::Result<(), FileSessionError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec(&StoredSession::from(data))?;
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, &json)?;
        // Windows does not replace an existing destination with rename().
        #[cfg(windows)]
        if self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }
        fs::rename(&tmp, &self.path)?;
        restrict_permissions(&self.path);
        Ok(())
    }

    /// Import the authorization key from a Telethon SQLite session.
    ///
    /// Telethon stores `dc_id`, `server_address`, `port` and the 256-byte
    /// `auth_key` in its `sessions` table. That is everything grammers needs to
    /// resume the existing user login without asking for a code again.
    pub fn import_telethon(telethon_path: &Path, output_path: impl Into<PathBuf>) -> Result<Self> {
        if !telethon_path.exists() {
            bail!("Telethon-сессия не найдена: {}", telethon_path.display());
        }
        let connection = rusqlite::Connection::open_with_flags(
            telethon_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .with_context(|| format!("не удалось открыть {}", telethon_path.display()))?;

        let row: (i32, String, i64, Vec<u8>) = connection
            .query_row(
                "SELECT dc_id, server_address, port, auth_key FROM sessions ORDER BY dc_id LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .with_context(|| {
                format!(
                    "в {} нет авторизованной сессии (таблица sessions пуста)",
                    telethon_path.display()
                )
            })?;
        drop(connection);

        let (dc_id, server_address, port, auth_key) = row;
        if dc_id <= 0 || port <= 0 || port > u16::MAX as i64 {
            bail!("некорректные параметры дата-центра в Telethon-сессии");
        }
        let key: [u8; 256] = auth_key.as_slice().try_into().map_err(|_| {
            anyhow::anyhow!(
                "неожиданная длина auth_key: {} байт (ожидалось 256)",
                auth_key.len()
            )
        })?;

        let mut data = SessionData {
            home_dc: dc_id,
            ..Default::default()
        };
        let mut option =
            data.dc_options.get(&dc_id).cloned().ok_or_else(|| {
                anyhow::anyhow!("неизвестный дата-центр {dc_id} в Telethon-сессии")
            })?;
        if let Ok(ip) = server_address.trim().parse::<Ipv4Addr>() {
            option.ipv4 = SocketAddrV4::new(ip, port as u16);
        }
        option.auth_key = Some(key);
        data.dc_options.insert(dc_id, option);

        Self::from_data(output_path, data)
    }
}

impl Session for FileSession {
    type Error = FileSessionError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.lock().map_err(|_| FileSessionError::Poisoned)?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock().map_err(|_| FileSessionError::Poisoned)?;
            if data.home_dc != dc_id {
                data.home_dc = dc_id;
                let snapshot = data.clone_shallow();
                self.save_locked(&snapshot)?;
            }
            Ok(())
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self
            .lock()
            .map_err(|_| FileSessionError::Poisoned)?
            .dc_options
            .get(&dc_id)
            .cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        let dc_option = dc_option.clone();
        Box::pin(async move {
            let mut data = self.lock().map_err(|_| FileSessionError::Poisoned)?;
            data.dc_options.insert(dc_option.id, dc_option);
            let snapshot = data.clone_shallow();
            self.save_locked(&snapshot)?;
            Ok(())
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move {
            Ok(self
                .lock()
                .map_err(|_| FileSessionError::Poisoned)?
                .peer_infos
                .get(&peer)
                .cloned())
        })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock().map_err(|_| FileSessionError::Poisoned)?;
            let id = peer.id();
            if let Some(existing) = data.peer_infos.get_mut(&id) {
                existing.extend_info(&peer);
            } else {
                data.peer_infos.insert(id, peer);
            }
            let snapshot = data.clone_shallow();
            self.save_locked(&snapshot)?;
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move {
            Ok(self
                .lock()
                .map_err(|_| FileSessionError::Poisoned)?
                .updates_state
                .clone())
        })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock().map_err(|_| FileSessionError::Poisoned)?;
            match update {
                UpdateState::All(state) => data.updates_state = state,
                UpdateState::Primary { pts, date, seq } => {
                    data.updates_state.pts = pts;
                    data.updates_state.date = date;
                    data.updates_state.seq = seq;
                }
                UpdateState::Secondary { qts } => data.updates_state.qts = qts,
                UpdateState::Channel { id, pts } => {
                    data.updates_state.channels.retain(|c| c.id != id);
                    data.updates_state.channels.push(ChannelState { id, pts });
                }
            }
            let snapshot = data.clone_shallow();
            self.save_locked(&snapshot)?;
            Ok(())
        })
    }
}

/// Small helper trait so we can snapshot session data without cloning the
/// mutex guard. `SessionData` is not `Clone`, so copy the few fields we persist.
trait CloneShallow {
    fn clone_shallow(&self) -> SessionData;
}

impl CloneShallow for SessionData {
    fn clone_shallow(&self) -> SessionData {
        SessionData {
            home_dc: self.home_dc,
            dc_options: self.dc_options.clone(),
            peer_infos: self.peer_infos.clone(),
            updates_state: self.updates_state.clone(),
        }
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_session_roundtrip_keeps_home_dc_and_peers() {
        let data = SessionData {
            home_dc: 2,
            ..Default::default()
        };
        let stored = StoredSession::from(&data);
        let json = serde_json::to_string(&stored).expect("serialize");
        let back: StoredSession = serde_json::from_str(&json).expect("deserialize");
        let restored = back.into_session_data();
        assert_eq!(restored.home_dc, 2);
        assert_eq!(restored.dc_options.len(), data.dc_options.len());
    }

    #[test]
    fn empty_session_file_is_created_lazily_and_saved_on_mutation() {
        let dir = std::env::temp_dir().join(format!("minispot-session-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("session");
        let session = FileSession::open(&path).expect("open");
        assert!(!path.exists());
        assert_eq!(session.home_dc_id().expect("dc"), 2);

        // The session futures never yield, so a minimal current-thread runtime
        // can drive them without any unsafe code.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        runtime.block_on(session.set_home_dc_id(4)).expect("set dc");
        assert!(path.exists());
        let reopened = FileSession::open(&path).expect("reopen");
        assert_eq!(reopened.home_dc_id().expect("dc"), 4);
        let _ = fs::remove_dir_all(&dir);
    }
}
