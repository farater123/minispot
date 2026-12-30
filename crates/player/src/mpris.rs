//! OS media controls (MPRIS on Linux, SMTC on Windows, Now Playing on macOS)
//! via `souvlaki`.
//!
//! The integration is best-effort: on headless systems without a D-Bus session
//! bus, initialisation fails and the player simply keeps working without
//! system media integration.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use log::{debug, info};
use minispot_core::Track;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, PlatformConfig,
};

pub struct Mpris {
    controls: Option<MediaControls>,
    tx: Sender<MediaControlEvent>,
    rx: Receiver<MediaControlEvent>,
    last_playback: Option<MediaPlayback>,
    last_volume: Option<f64>,
    last_cover: Option<String>,
}

impl Mpris {
    pub fn new() -> Self {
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
            tx,
            rx,
            last_playback: None,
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
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        let Some(controls) = &mut self.controls else {
            return;
        };
        let volume = volume.clamp(0.0, 1.0);
        if self
            .last_volume
            .is_some_and(|previous| (previous - volume).abs() < 0.002)
        {
            return;
        }
        match controls.set_volume(volume) {
            Ok(()) => self.last_volume = Some(volume),
            Err(err) => debug!("MPRIS set_volume: {err}"),
        }
    }
}

impl Default for Mpris {
    fn default() -> Self {
        Self::new()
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
        let mut media = Mpris::new();
        if !media.available() {
            media.set_playback(MediaPlayback::Stopped);
            media.set_volume(0.5);
            assert!(media.events().is_empty());
            let _ = media.tx.send(MediaControlEvent::Toggle);
            assert_eq!(media.events().len(), 1);
        }
    }
}
