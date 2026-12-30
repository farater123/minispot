//! OS media controls (MPRIS on Linux, SMTC on Windows, Now Playing on macOS)
//! via `souvlaki`.
//!
//! The integration is best-effort: on headless systems without a D-Bus session
//! bus, initialisation fails and the player simply keeps working without
//! system media integration.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use log::{debug, info};
use minispot_core::Track;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};

pub struct Mpris {
    controls: Option<MediaControls>,
    #[cfg(test)]
    tx: std::sync::mpsc::Sender<MediaControlEvent>,
    rx: Receiver<MediaControlEvent>,
    /// Last playback state sent to the OS (without progress).
    last_playback: Option<MediaPlayback>,
    /// Last progress update sent to the OS, used for rate limiting.
    last_progress: Option<(crate::audio::PlaybackState, Instant)>,
    last_volume: Option<f64>,
    last_cover: Option<String>,
}

impl Mpris {
    /// `repaint` is woken whenever an OS media event arrives, so commands are
    /// handled even while the UI is idle (paused and not repainting).
    pub fn new(repaint: Option<eframe::egui::Context>) -> Self {
        let (tx, rx) = mpsc::channel();
        let config = PlatformConfig {
            display_name: "minispot",
            dbus_name: "com.minispot.player",
            hwnd: None,
        };
        let controls = match MediaControls::new(config) {
            Ok(mut controls) => {
                let event_tx = tx.clone();
                match controls.attach(move |event| {
                    let _ = event_tx.send(event);
                    if let Some(ctx) = &repaint {
                        ctx.request_repaint();
                    }
                }) {
                    Ok(()) => {
                        info!("системные медиа-контролы подключены (MPRIS/SMTC)");
                        Some(controls)
                    }
                    Err(err) => {
                        debug!("не удалось подписаться на события MPRIS: {err}");
                        None
                    }
                }
            }
            Err(err) => {
                debug!("системные медиа-контролы недоступны: {err}");
                None
            }
        };
        Self {
            controls,
            #[cfg(test)]
            tx,
            rx,
            last_playback: None,
            last_progress: None,
            last_volume: None,
            last_cover: None,
        }
    }

    pub fn available(&self) -> bool {
        self.controls.is_some()
    }

    /// Drain pending events from the OS media controls.
    pub fn events(&self) -> Vec<MediaControlEvent> {
        self.rx.try_iter().collect()
    }

    pub fn set_track(&mut self, track: &Track, cover: Option<&Path>) {
        let Some(controls) = &mut self.controls else {
            return;
        };
        let cover_url = cover.and_then(file_url);
        let metadata = MediaMetadata {
            title: Some(track.display_title()),
            artist: Some(track.display_artist()),
            album: track.display_album(),
            cover_url: cover_url.as_deref(),
            duration: (track.duration > 0).then(|| Duration::from_secs(track.duration as u64)),
        };
        if let Err(err) = controls.set_metadata(metadata) {
            debug!("MPRIS set_metadata: {err}");
        }
        self.last_cover = cover_url;
        // A new track starts at position zero: force the next progress push.
        self.last_progress = None;
    }

    pub fn set_playback(&mut self, playback: MediaPlayback) {
        let Some(controls) = &mut self.controls else {
            return;
        };
        if self.last_playback.as_ref() == Some(&playback) {
            return;
        }
        if let Err(err) = controls.set_playback(playback.clone()) {
            debug!("MPRIS set_playback: {err}");
        } else {
            self.last_playback = Some(playback);
            self.last_progress = None;
        }
    }

    /// Publish the current playback state together with the playback
    /// position. `MediaPlayback::progress` is the only way souvlaki lets an
    /// MPRIS client read `Position`.
    ///
    /// Souvlaki's D-Bus loop processes at most one queued update per second,
    /// so progress is refreshed every two seconds; flooding it would build a
    /// backlog and make status changes lag behind the player.
    pub fn set_progress(&mut self, state: crate::audio::PlaybackState, position: Duration) {
        use crate::audio::PlaybackState;
        if self.controls.is_none() || state == PlaybackState::Stopped {
            return;
        }
        let due = match &self.last_progress {
            Some((last_state, at)) => {
                *last_state != state || at.elapsed() >= Duration::from_secs(2)
            }
            None => true,
        };
        if !due {
            return;
        }
        let (playback, bare) = match state {
            PlaybackState::Playing => (
                MediaPlayback::Playing {
                    progress: Some(MediaPosition(position)),
                },
                MediaPlayback::Playing { progress: None },
            ),
            PlaybackState::Paused => (
                MediaPlayback::Paused {
                    progress: Some(MediaPosition(position)),
                },
                MediaPlayback::Paused { progress: None },
            ),
            PlaybackState::Stopped => return,
        };
        let Some(controls) = &mut self.controls else {
            return;
        };
        match controls.set_playback(playback) {
            Ok(()) => {
                self.last_playback = Some(bare);
                self.last_progress = Some((state, Instant::now()));
            }
            Err(err) => debug!("MPRIS set_progress: {err}"),
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        if self.controls.is_none() {
            return;
        }
        let volume = volume.clamp(0.0, 1.0);
        if self
            .last_volume
            .is_some_and(|previous| (previous - volume).abs() < 0.002)
        {
            return;
        }
        // souvlaki's Windows SMTC backend has no set_volume API; remember the
        // value locally so repeated updates stay cheap and portable.
        #[cfg(not(target_os = "windows"))]
        if let Some(controls) = &mut self.controls {
            match controls.set_volume(volume) {
                Ok(()) => self.last_volume = Some(volume),
                Err(err) => debug!("MPRIS set_volume: {err}"),
            }
        }
        #[cfg(target_os = "windows")]
        {
            self.last_volume = Some(volume);
        }
    }
}

impl Default for Mpris {
    fn default() -> Self {
        Self::new(None)
    }
}

/// Convert a local path to a `file://` URI usable as MPRIS `mpris:artUrl`.
fn file_url(path: &Path) -> Option<String> {
    let raw = path.to_str()?;
    let mut encoded = String::with_capacity(raw.len() + 8);
    encoded.push_str("file://");
    for ch in raw.chars() {
        match ch {
            ' ' => encoded.push_str("%20"),
            '#' => encoded.push_str("%23"),
            '?' => encoded.push_str("%3F"),
            '%' => encoded.push_str("%25"),
            _ => encoded.push(ch),
        }
    }
    Some(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_file_uri() {
        assert_eq!(
            file_url(Path::new("/music/a b#1.mp3")).as_deref(),
            Some("file:///music/a%20b%231.mp3")
        );
        assert_eq!(
            file_url(Path::new("C:\\Music\\track.mp3")).as_deref(),
            Some("file://C:\\Music\\track.mp3")
        );
    }

    #[test]
    fn unavailable_mpris_is_silent() {
        let mut media = Mpris::new(None);
        if !media.available() {
            media.set_playback(MediaPlayback::Stopped);
            media.set_volume(0.5);
            assert!(media.events().is_empty());
            let _ = media.tx.send(MediaControlEvent::Toggle);
            assert_eq!(media.events().len(), 1);
        }
    }
}
