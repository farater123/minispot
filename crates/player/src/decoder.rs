//! Streaming Symphonia decoder that plugs into a `rodio::Sink` as a `Source`.
//!
//! It replaces `rodio::Decoder` for file playback. `rodio 0.19` wraps files in
//! a media source that reports no byte length, which makes Symphonia's ISO/MP4
//! demuxer reject otherwise seekable files with a seek error; `rodio` then
//! turns that error into a panic during initialisation. Passing the `File`
//! itself to Symphonia gives the demuxer the length it needs, avoids the panic
//! and enables accurate seeking. All supported formats are decoded lazily, so
//! audio is never held in memory as a whole.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{debug, warn};
use rodio::source::SeekError;
use rodio::Source;
use symphonia::core::audio::{AudioBufferRef, SampleBuffer, SignalSpec};
use symphonia::core::codecs::{
    CodecParameters, Decoder as SymphoniaDecoder, DecoderOptions, CODEC_TYPE_NULL,
};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, Packet, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};
use symphonia::default::{get_codecs, get_probe};

/// Number of consecutive undecodable packets tolerated before giving up.
const MAX_DECODE_RETRIES: usize = 3;

/// A cache file that is still being downloaded: reads at the current end block
/// until more data arrives, the download completes (`done`) or fails (`failed`).
struct GrowingFile {
    file: File,
    done: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl Read for GrowingFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let started = Instant::now();
        loop {
            let read = self.file.read(buf)?;
            if read > 0 {
                return Ok(read);
            }
            if self.done.load(Ordering::SeqCst) || self.failed.load(Ordering::SeqCst) {
                return Ok(0);
            }
            if started.elapsed() > Duration::from_secs(120) {
                return Ok(0);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Seek for GrowingFile {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

impl MediaSource for GrowingFile {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.file.metadata().ok().map(|meta| meta.len())
    }
}

/// A lazily decoded audio file implementing `rodio::Source`.
pub struct FileSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn SymphoniaDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    spec: SignalSpec,
    buffer: SampleBuffer<i16>,
    /// Offset of the next sample inside `buffer`.
    offset: usize,
    total_duration: Option<Duration>,
    finished: bool,
}

impl FileSource {
    /// Open and probe an audio file for streaming playback.
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|err| format!("не удалось открыть файл: {err}"))?;
        let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        if len == 0 {
            return Err("файл пуст".to_string());
        }
        Self::from_source(Box::new(file), path)
    }

    /// Open a cache file that is still being written by the stream downloader.
    /// Reads block at EOF until `done` or `failed` is set.
    pub fn open_growing(
        path: &Path,
        done: Arc<AtomicBool>,
        failed: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let file = File::open(path).map_err(|err| format!("не удалось открыть файл: {err}"))?;
        let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        if len == 0 {
            return Err("файл пуст".to_string());
        }
        let source = GrowingFile { file, done, failed };
        Self::from_source(Box::new(source), path)
    }

    fn from_source(source: Box<dyn MediaSource>, path: &Path) -> Result<Self, String> {
        let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            hint.with_extension(&ext.to_ascii_lowercase());
        }
        let format_opts = FormatOptions {
            enable_gapless: true,
            ..Default::default()
        };
        let probed = get_probe()
            .format(&hint, mss, &format_opts, &MetadataOptions::default())
            .map_err(|err| format!("не удалось определить аудиоформат: {err}"))?;
        let mut format = probed.format;

        // Pick the first track the codec registry can actually decode. This
        // skips video/data tracks and unsupported codecs instead of failing on
        // the first entry.
        let mut selected: Option<(u32, CodecParameters, Box<dyn SymphoniaDecoder>)> = None;
        for track in format.tracks() {
            if track.codec_params.codec == CODEC_TYPE_NULL {
                continue;
            }
            let params = track.codec_params.clone();
            if let Ok(decoder) = get_codecs().make(&params, &DecoderOptions::default()) {
                selected = Some((track.id, params, decoder));
                break;
            }
        }
        let (track_id, codec_params, mut decoder) =
            selected.ok_or_else(|| "в файле нет поддерживаемой аудиодорожки".to_string())?;

        let time_base = codec_params.time_base;
        let total_duration = time_base
            .zip(codec_params.n_frames)
            .and_then(|(base, frames)| {
                let time = base.calc_time(frames);
                Duration::try_from_secs_f64(time.seconds as f64 + time.frac).ok()
            })
            .filter(|duration| !duration.is_zero());

        let (spec, buffer) = decode_first(&mut *format, &mut *decoder, track_id)?;

        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            spec,
            buffer,
            offset: 0,
            total_duration,
            finished: false,
        })
    }

    /// Read the next packet belonging to the selected audio track.
    fn read_track_packet(&mut self) -> Result<Packet, SymphoniaError> {
        loop {
            let packet = self.format.next_packet()?;
            if packet.track_id() == self.track_id {
                return Ok(packet);
            }
        }
    }

    /// Decode the next packet into `buffer`. Returns `false` at end of stream
    /// or on an unrecoverable error (after logging it).
    fn fill_buffer(&mut self) -> bool {
        if self.finished {
            return false;
        }
        let mut decode_errors = 0usize;
        loop {
            let packet = match self.read_track_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(err)) => {
                    if err.kind() != std::io::ErrorKind::UnexpectedEof {
                        debug!("ошибка чтения аудиопотока: {err}");
                    }
                    self.finished = true;
                    return false;
                }
                Err(err) => {
                    warn!("ошибка демуксера аудио: {err}");
                    self.finished = true;
                    return false;
                }
            };

            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let (spec, buffer) = make_buffer(decoded);
                    self.spec = spec;
                    self.buffer = buffer;
                    self.offset = 0;
                    if self.buffer.samples().is_empty() {
                        continue;
                    }
                    return true;
                }
                Err(SymphoniaError::DecodeError(message)) => {
                    decode_errors += 1;
                    if decode_errors > MAX_DECODE_RETRIES {
                        warn!("не удалось декодировать аудио: {message}");
                        self.finished = true;
                        return false;
                    }
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                }
                Err(err) => {
                    warn!("не удалось декодировать аудио: {err}");
                    self.finished = true;
                    return false;
                }
            }
        }
    }
}

impl Iterator for FileSource {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        if self.offset >= self.buffer.samples().len() && !self.fill_buffer() {
            return None;
        }
        let sample = *self.buffer.samples().get(self.offset)?;
        self.offset += 1;
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, None)
    }
}

impl Source for FileSource {
    fn current_frame_len(&self) -> Option<usize> {
        let remaining = self.buffer.samples().len().saturating_sub(self.offset);
        (remaining > 0).then_some(remaining)
    }

    fn channels(&self) -> u16 {
        self.spec.channels.count().max(1) as u16
    }

    fn sample_rate(&self) -> u32 {
        self.spec.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total_duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        // Some demuxers cannot seek to the exact end of the stream; stopping a
        // few milliseconds short behaves like reaching the end.
        let mut target = pos;
        if let Some(total) = self.total_duration {
            let margin = Duration::from_millis(20);
            target = if total > margin {
                target.min(total - margin)
            } else {
                Duration::ZERO
            };
        }

        let time = Time::from(target.as_secs_f64());
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: None,
                },
            )
            .map_err(|err| seek_error(format!("ошибка перемотки: {err}")))?;

        self.decoder.reset();
        self.finished = false;

        let rate = self.spec.rate;
        let channels = self.channels() as usize;
        let mut frames_to_skip = ticks_to_frames(
            seeked.required_ts.saturating_sub(seeked.actual_ts),
            self.time_base,
            rate,
        );

        let mut packet = loop {
            let packet = self
                .read_track_packet()
                .map_err(|err| seek_error(format!("ошибка чтения при перемотке: {err}")))?;
            let frames = ticks_to_frames(packet.dur(), self.time_base, rate);
            if frames > frames_to_skip {
                break packet;
            }
            frames_to_skip -= frames;
        };

        let mut decode_errors = 0usize;
        let decoded = loop {
            match self.decoder.decode(&packet) {
                Ok(decoded) => break decoded,
                Err(SymphoniaError::DecodeError(message)) => {
                    decode_errors += 1;
                    if decode_errors > MAX_DECODE_RETRIES {
                        return Err(seek_error(format!(
                            "не удалось декодировать аудио при перемотке: {message}"
                        )));
                    }
                    packet = self
                        .read_track_packet()
                        .map_err(|err| seek_error(format!("ошибка чтения при перемотке: {err}")))?;
                }
                Err(err) => {
                    return Err(seek_error(format!(
                        "не удалось декодировать аудио при перемотке: {err}"
                    )));
                }
            }
        };

        let (spec, buffer) = make_buffer(decoded);
        self.spec = spec;
        self.buffer = buffer;
        let skip = (frames_to_skip as usize)
            .saturating_mul(channels)
            .min(self.buffer.samples().len());
        self.offset = skip;
        Ok(())
    }
}

/// Decode the first audio packet, turning "no data" and decode failures into
/// human-readable errors.
fn decode_first(
    format: &mut dyn FormatReader,
    decoder: &mut dyn SymphoniaDecoder,
    track_id: u32,
) -> Result<(SignalSpec, SampleBuffer<i16>), String> {
    let mut decode_errors = 0usize;
    loop {
        let packet = loop {
            match format.next_packet() {
                Ok(packet) => {
                    if packet.track_id() == track_id {
                        break packet;
                    }
                }
                Err(SymphoniaError::IoError(err)) => {
                    if err.kind() == std::io::ErrorKind::UnexpectedEof {
                        return Err("в файле нет аудиоданных".to_string());
                    }
                    return Err(format!("ошибка чтения аудио: {err}"));
                }
                Err(err) => return Err(format!("ошибка демуксера аудио: {err}")),
            }
        };

        match decoder.decode(&packet) {
            Ok(decoded) => return Ok(make_buffer(decoded)),
            Err(SymphoniaError::DecodeError(message)) => {
                decode_errors += 1;
                if decode_errors > MAX_DECODE_RETRIES {
                    return Err(format!("не удалось декодировать аудио: {message}"));
                }
            }
            Err(SymphoniaError::ResetRequired) => decoder.reset(),
            Err(err) => return Err(format!("не удалось декодировать аудио: {err}")),
        }
    }
}

fn make_buffer(decoded: AudioBufferRef<'_>) -> (SignalSpec, SampleBuffer<i16>) {
    let spec = decoded.spec().to_owned();
    let duration = symphonia::core::units::Duration::from(decoded.capacity() as u64);
    let mut buffer = SampleBuffer::<i16>::new(duration, spec);
    buffer.copy_interleaved_ref(decoded);
    (spec, buffer)
}

/// Convert a duration expressed in the track's timebase ticks into sample
/// frames. Falls back to treating ticks as frames when no timebase is known.
fn ticks_to_frames(ticks: u64, time_base: Option<TimeBase>, sample_rate: u32) -> u64 {
    match time_base {
        Some(base) if base.denom > 0 => {
            let seconds = ticks as f64 * f64::from(base.numer) / f64::from(base.denom);
            (seconds * f64::from(sample_rate)).round().max(0.0) as u64
        }
        _ => ticks,
    }
}

fn seek_error(message: String) -> SeekError {
    SeekError::Other(Box::new(std::io::Error::other(message)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Write a short 8 kHz mono 16-bit PCM WAV file.
    fn write_wav(dir: &Path, name: &str, samples: u32) -> std::path::PathBuf {
        let path = dir.join(name);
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
            let value = ((i as f32 * 0.2).sin() * 8000.0) as i16;
            out.extend_from_slice(&value.to_le_bytes());
        }
        let mut file = File::create(&path).expect("create wav");
        file.write_all(&out).expect("write wav");
        path
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("minispot-decoder-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn decodes_wav_and_seeks() {
        let dir = temp_dir("wav");
        let path = write_wav(&dir, "tone.wav", 8000);
        let mut source = FileSource::open(&path).expect("open");
        assert_eq!(source.channels(), 1);
        assert_eq!(source.sample_rate(), 8000);
        assert_eq!(source.total_duration(), Some(Duration::from_secs(1)));

        let first = source.next().expect("first sample");
        let expected = ((0.0_f32).sin() * 8000.0) as i16;
        assert!((i32::from(first) - i32::from(expected)).abs() <= 1);

        source
            .try_seek(Duration::from_millis(500))
            .expect("seek to middle");
        // The WAV demuxer seeks to a packet boundary before the target and
        // leaves the remaining samples of that packet to be skipped, so check
        // the resulting playback position via the number of samples left.
        let tail = std::iter::from_fn(|| source.next()).count();
        assert!(
            (3900..=4000).contains(&tail),
            "expected ~4000 samples after seeking to 0.5s, got {tail}"
        );

        source
            .try_seek(Duration::from_secs(5))
            .expect("clamped seek");
        // Seeking to the very end lands in the last 20 ms so decoders that
        // cannot seek exactly to EOF still succeed.
        let tail = std::iter::from_fn(|| source.next()).count();
        assert!(tail <= 200, "expected at most 20 ms left, got {tail}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_missing_empty_and_garbage_files() {
        let dir = temp_dir("bad");
        assert!(FileSource::open(&dir.join("missing.mp3")).is_err());

        let empty = dir.join("empty.mp3");
        std::fs::write(&empty, b"").expect("write empty");
        assert!(FileSource::open(&empty).is_err());

        let garbage = dir.join("garbage.mp3");
        std::fs::write(&garbage, b"not really an audio file at all").expect("write garbage");
        assert!(FileSource::open(&garbage).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
