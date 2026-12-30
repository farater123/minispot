//! Audio playback with a graceful fallback when no output device exists.
//!
//! `rodio` streams decoded audio directly from disk (nothing is buffered in
//! memory) on a dedicated audio thread. In headless environments (CI, Xvfb,
//! containers without ALSA) `OutputStream::try_default()` fails; instead of
//! crashing, the engine switches to a wall-clock timer so the whole UI and all
//! playback logic remain usable and testable.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{info, warn};
use rodio::{OutputStream, OutputStreamHandle, Sink};

use crate::decoder::FileSource;

/// High-level playback state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

/// Streaming audio player.
pub struct AudioEngine {
    // Declaration order matters for drop: stop the sink before the output
    // stream that owns the mixer.
    sink: Option<Sink>,
    handle: Option<OutputStreamHandle>,
    _stream: Option<OutputStream>,
    state: PlaybackState,
    volume: f32,
    duration: f64,
    fallback_pos: f64,
    last_tick: Instant,
}

impl AudioEngine {
    /// Create an engine on the default output device, or a timer fallback when
    /// no device is available.
    pub fn new(volume: f32) -> Self {
        match OutputStream::try_default() {
            Ok((stream, handle)) => match Sink::try_new(&handle) {
                Ok(sink) => {
                    sink.set_volume(volume);
                    info!("аудиовыход открыт (rodio/cpal)");
                    Self {
                        sink: Some(sink),
                        handle: Some(handle),
                        _stream: Some(stream),
                        state: PlaybackState::Stopped,
                        volume,
                        duration: 0.0,
                        fallback_pos: 0.0,
                        last_tick: Instant::now(),
                    }
                }
                Err(err) => {
                    warn!("не удалось создать аудиопоток ({err}); включён резервный таймер");
                    Self::without_device(volume)
                }
            },
            Err(err) => {
                warn!("аудиоустройство недоступно ({err}); включён резервный таймер без звука");
                Self::without_device(volume)
            }
        }
    }

    fn without_device(volume: f32) -> Self {
        Self {
            sink: None,
            handle: None,
            _stream: None,
            state: PlaybackState::Stopped,
            volume,
            duration: 0.0,
            fallback_pos: 0.0,
            last_tick: Instant::now(),
        }
    }

    /// True when a real output device is in use (false = timer fallback).
    pub fn has_output_device(&self) -> bool {
        self.handle.is_some()
    }

    /// Load a file for playback without starting it. The previous track is
    /// stopped. Nothing is read into memory: rodio decodes lazily.
    pub fn load(&mut self, path: &Path, duration: f64) -> Result<(), String> {
        self.stop();
        let duration = if duration.is_finite() && duration > 0.0 {
            duration
        } else {
            0.0
        };

        if let Some(handle) = self.handle.clone() {
            let source = FileSource::open(path)?;
            let sink =
                Sink::try_new(&handle).map_err(|err| format!("не удалось создать поток: {err}"))?;
            sink.set_volume(self.volume);
            sink.append(source);
            sink.pause();
            self.sink = Some(sink);
        } else {
            let metadata =
                std::fs::metadata(path).map_err(|err| format!("не удалось открыть файл: {err}"))?;
            if metadata.len() == 0 {
                return Err("файл пуст".to_string());
            }
        }

        self.duration = duration;
        self.fallback_pos = 0.0;
        self.last_tick = Instant::now();
        self.state = PlaybackState::Stopped;
        Ok(())
    }

    /// Load a growing cache file (online stream) for playback. Reads block at
    /// EOF until the downloader finishes, so playback starts after the first
    /// ~256 KiB without waiting for the whole track.
    pub fn load_growing(
        &mut self,
        path: &Path,
        duration: f64,
        done: Arc<AtomicBool>,
        failed: Arc<AtomicBool>,
    ) -> Result<(), String> {
        self.stop();
        let duration = if duration.is_finite() && duration > 0.0 {
            duration
        } else {
            0.0
        };
        if let Some(handle) = self.handle.clone() {
            let source = FileSource::open_growing(path, done, failed)?;
            let sink =
                Sink::try_new(&handle).map_err(|err| format!("не удалось создать поток: {err}"))?;
            sink.set_volume(self.volume);
            sink.append(source);
            sink.pause();
            self.sink = Some(sink);
        } else {
            let metadata =
                std::fs::metadata(path).map_err(|err| format!("не удалось открыть файл: {err}"))?;
            if metadata.len() == 0 {
                return Err("файл пуст".to_string());
            }
        }
        self.duration = duration;
        self.fallback_pos = 0.0;
        self.last_tick = Instant::now();
        self.state = PlaybackState::Stopped;
        Ok(())
    }

    /// Resume (or start) the loaded track.
    pub fn play(&mut self) {
        if let Some(sink) = &self.sink {
            if sink.empty() && self.duration > 0.0 {
                // The track already reached its end; the caller is expected to
                // reload before calling play, so nothing to do here.
                return;
            }
            sink.play();
        }
        if self.state == PlaybackState::Stopped
            && self.duration > 0.0
            && self.fallback_pos >= self.duration
        {
            self.fallback_pos = 0.0;
        }
        self.last_tick = Instant::now();
        self.state = PlaybackState::Playing;
    }

    /// Pause playback, preserving the position.
    pub fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            self.sync_fallback();
        }
        if let Some(sink) = &self.sink {
            sink.pause();
        }
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
        }
    }

    /// Loaded track starts paused at `secs` (used when restoring the last
    /// session without unexpectedly starting playback).
    pub fn pause_at(&mut self, secs: f64) {
        if let Err(err) = self.seek(secs) {
            warn!("не удалось восстановить позицию {secs:.1} c: {err}");
        }
        if let Some(sink) = &self.sink {
            sink.pause();
        }
        self.state = PlaybackState::Paused;
        self.last_tick = Instant::now();
    }

    /// Stop playback and release the current decoder.
    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.state = PlaybackState::Stopped;
        self.fallback_pos = 0.0;
        self.last_tick = Instant::now();
    }

    /// Current playback state.
    pub fn state(&self) -> PlaybackState {
        self.state
    }

    pub fn is_playing(&self) -> bool {
        self.state == PlaybackState::Playing
    }

    pub fn is_paused(&self) -> bool {
        self.state == PlaybackState::Paused
    }

    /// Current position in seconds.
    pub fn position(&mut self) -> f64 {
        let raw = if let Some(sink) = &self.sink {
            sink.get_pos().as_secs_f64()
        } else {
            self.sync_fallback();
            self.fallback_pos
        };
        if self.duration > 0.0 {
            raw.clamp(0.0, self.duration)
        } else {
            raw.max(0.0)
        }
    }

    /// Track duration in seconds (0 when unknown).
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Seek in seconds. Clamped to the track bounds.
    pub fn seek(&mut self, secs: f64) -> Result<(), String> {
        let mut target = secs.max(0.0);
        if self.duration > 0.0 {
            target = target.min(self.duration);
        }
        if let Some(sink) = &self.sink {
            sink.try_seek(Duration::from_secs_f64(target))
                .map_err(|err| format!("перемотка не поддерживается: {err}"))?;
        }
        self.fallback_pos = target;
        self.last_tick = Instant::now();
        Ok(())
    }

    /// Set the volume in `0.0..=1.0`.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(sink) = &self.sink {
            sink.set_volume(self.volume);
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// True when the current track has reached its natural end.
    pub fn is_finished(&mut self) -> bool {
        if self.state != PlaybackState::Playing {
            return false;
        }
        if let Some(sink) = &self.sink {
            return sink.empty();
        }
        self.sync_fallback();
        self.duration > 0.0 && self.fallback_pos >= self.duration
    }

    fn sync_fallback(&mut self) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;
        if self.sink.is_none() && self.state == PlaybackState::Playing {
            self.fallback_pos += dt;
            if self.duration > 0.0 {
                self.fallback_pos = self.fallback_pos.min(self.duration);
            }
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silence_file(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("minispot-audio-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("tone.wav");
        // 0.1 second of 8 kHz mono 16-bit PCM.
        let samples: u32 = 800;
        let data_len = samples * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&16000u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..samples {
            let v = ((i as f32 * 0.2).sin() * 8000.0) as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&path, out).expect("write wav");
        path
    }

    #[test]
    fn fallback_engine_tracks_position_and_finishes() {
        let path = silence_file("fallback");
        let mut engine = AudioEngine::without_device(0.5);
        assert!(!engine.has_output_device());
        engine.load(&path, 0.1).expect("load");
        assert_eq!(engine.state(), PlaybackState::Stopped);
        assert!(engine.position().abs() < 1e-9);

        engine.play();
        assert!(engine.is_playing());
        std::thread::sleep(Duration::from_millis(30));
        let pos = engine.position();
        assert!((0.01..0.095).contains(&pos), "unexpected position {pos}");

        engine.pause();
        let paused = engine.position();
        std::thread::sleep(Duration::from_millis(20));
        assert!((engine.position() - paused).abs() < 1e-6);
        assert!(!engine.is_finished());

        engine.play();
        std::thread::sleep(Duration::from_millis(100));
        assert!(engine.is_finished());
        assert!((engine.position() - 0.1).abs() < 1e-6);

        engine.seek(0.04).expect("seek");
        assert!((engine.position() - 0.04).abs() < 1e-6);
        engine.seek(99.0).expect("clamped");
        assert!((engine.position() - 0.1).abs() < 1e-6);
        engine.set_volume(2.0);
        assert_eq!(engine.volume(), 1.0);
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn missing_file_and_empty_file_are_errors() {
        let mut engine = AudioEngine::without_device(0.8);
        assert!(engine
            .load(Path::new("/definitely/missing.wav"), 1.0)
            .is_err());
        let dir = std::env::temp_dir().join(format!("minispot-audio-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let empty = dir.join("empty.wav");
        std::fs::write(&empty, b"").expect("write");
        assert!(engine.load(&empty, 1.0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
