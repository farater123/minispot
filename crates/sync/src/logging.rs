use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt::time::ChronoLocal;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;

/// How many rotated files (`sync.log.1` ... `sync.log.N`) are kept.
const KEEP_ROTATED: usize = 5;

/// Append-only log file that rotates itself once it would exceed `max_bytes`.
pub struct RotatingFile {
    path: PathBuf,
    max_bytes: u64,
    file: File,
}

impl RotatingFile {
    pub fn open(path: impl Into<PathBuf>, max_bytes: u64) -> io::Result<Self> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let max_bytes = max_bytes.max(1024);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            path,
            max_bytes,
            file,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        let oldest = rotated_path(&self.path, KEEP_ROTATED);
        let _ = fs::remove_file(oldest);
        for index in (1..KEEP_ROTATED).rev() {
            let from = rotated_path(&self.path, index);
            let to = rotated_path(&self.path, index + 1);
            if from.exists() {
                let _ = fs::rename(from, to);
            }
        }
        // Close the current file before renaming it (required on Windows).
        self.file.flush()?;
        let placeholder = OpenOptions::new().read(true).open(&self.path)?;
        let old = std::mem::replace(&mut self.file, placeholder);
        drop(old);
        let _ = fs::rename(&self.path, rotated_path(&self.path, 1));
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        Ok(())
    }

    pub fn write_bytes(&mut self, buf: &[u8]) -> io::Result<()> {
        let current_len = self.file.metadata().map(|m| m.len()).unwrap_or(0);
        if current_len > 0 && current_len.saturating_add(buf.len() as u64) > self.max_bytes {
            self.rotate()?;
        }
        self.file.write_all(buf)
    }
}

fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

/// Cloneable writer shared between tracing layers.
#[derive(Clone)]
pub struct LogWriter {
    inner: Arc<Mutex<RotatingFile>>,
}

impl LogWriter {
    pub fn new(file: RotatingFile) -> Self {
        Self {
            inner: Arc::new(Mutex::new(file)),
        }
    }
}

impl<'a> MakeWriter<'a> for LogWriter {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("log mutex poisoned"))?;
        guard.write_bytes(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("log mutex poisoned"))?;
        guard.file.flush()
    }
}

/// Initialise tracing to both stderr and a rotating `sync.log`.
pub fn init(log_file: &Path, max_bytes: u64) -> Result<()> {
    let writer = LogWriter::new(
        RotatingFile::open(log_file, max_bytes)
            .with_context(|| format!("не удалось открыть лог {}", log_file.display()))?,
    );
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_timer(ChronoLocal::rfc_3339());

    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_target(false)
        .with_timer(ChronoLocal::rfc_3339());

    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init()
        .map_err(|err| anyhow::anyhow!("не удалось инициализировать логирование: {err}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_when_limit_is_reached_and_keeps_old_files() {
        let dir = std::env::temp_dir().join(format!("minispot-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("sync.log");
        let mut log = RotatingFile::open(&path, 1024).expect("open");

        log.write_bytes(&vec![b'a'; 700]).expect("first write");
        log.write_bytes(&vec![b'b'; 700])
            .expect("second write rotates");
        log.write_bytes(&[b'c'; 100]).expect("third write");

        let current = fs::read(&path).expect("current log");
        let rotated = fs::read(rotated_path(&path, 1)).expect("rotated log");
        assert_eq!(current.len(), 800);
        assert_eq!(rotated.len(), 700);
        assert!(rotated.iter().all(|&b| b == b'a'));

        // Repeated rotations never keep more than KEEP_ROTATED old files.
        for _ in 0..10 {
            log.write_bytes(&vec![b'd'; 600]).expect("write");
        }
        assert!(!rotated_path(&path, KEEP_ROTATED + 1).exists());
        assert!(rotated_path(&path, KEEP_ROTATED).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
