//! Telegram login / check / sync driven from the player UI.
//!
//! The heavy lifting (MTProto via grammers) lives in the `sync` binary. The
//! player spawns it as a child process with piped stdin/stdout so the user can
//! enter api_id/api_hash, phone, code and 2FA password directly in Настройки →
//! Telegram. Without Telegram configured the player keeps working locally.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

const MAX_LOG_LINES: usize = 200;

/// Which sync operation is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Login,
    Check,
    Sync,
}

impl JobKind {
    pub fn label(self) -> &'static str {
        match self {
            JobKind::Login => "Вход в Telegram",
            JobKind::Check => "Проверка соединения",
            JobKind::Sync => "Синхронизация",
        }
    }
}

struct Job {
    kind: JobKind,
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Arc<Mutex<VecDeque<String>>>,
    exit: Option<i32>,
}

/// State of the Telegram background process, owned by `App`.
#[derive(Default)]
pub struct TelegramState {
    job: Option<Job>,
    /// Tail of the child process output (for the status box in settings).
    pub log: VecDeque<String>,
    /// Last completion message and whether it is an error.
    pub status: Option<(String, bool)>,
    /// True after the phone number was sent and the code is awaited.
    pub waiting_code: bool,
}

impl TelegramState {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn current_kind(&self) -> Option<JobKind> {
        self.job.as_ref().map(|job| job.kind)
    }

    /// Locate the `sync` executable next to the player or in PATH.
    pub fn find_sync_binary() -> String {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let names: &[&str] = if cfg!(windows) {
                    &["sync.exe", "minispot-sync.exe"]
                } else {
                    &["sync", "minispot-sync"]
                };
                for name in names {
                    let candidate = dir.join(name);
                    if candidate.is_file() {
                        return candidate.display().to_string();
                    }
                }
            }
        }
        if cfg!(windows) {
            "sync.exe".to_string()
        } else {
            "sync".to_string()
        }
    }

    fn start(
        &mut self,
        kind: JobKind,
        config_path: &Path,
        library_dir: &Path,
    ) -> Result<(), String> {
        if self.job.is_some() {
            return Err("Дождитесь завершения текущей операции".to_string());
        }
        let program = Self::find_sync_binary();
        let mut command = Command::new(&program);
        command
            .arg("--config")
            .arg(config_path)
            .arg("--library")
            .arg(library_dir);
        match kind {
            JobKind::Login => {
                command.arg("--login");
            }
            JobKind::Check => {
                command.arg("--check");
            }
            JobKind::Sync => {}
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "Не найден бинарник sync рядом с плеером ({program}). \
                     Установите пакет minispot целиком или добавьте sync в PATH."
                )
            } else {
                format!("Не удалось запустить sync: {err}")
            }
        })?;
        let stdin = child.stdin.take();
        let lines: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(stdout) = child.stdout.take() {
            spawn_reader(stdout, Arc::clone(&lines));
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_reader(stderr, Arc::clone(&lines));
        }
        self.log.clear();
        self.status = None;
        self.waiting_code = false;
        self.job = Some(Job {
            kind,
            child,
            stdin,
            lines,
            exit: None,
        });
        Ok(())
    }

    /// Start `sync --login` and send the phone number (code request).
    pub fn request_login_code(
        &mut self,
        config_path: &Path,
        library_dir: &Path,
        phone: &str,
    ) -> Result<(), String> {
        let phone = phone.trim();
        if phone.is_empty() {
            return Err("Введите номер телефона в формате +79991234567".to_string());
        }
        self.start(JobKind::Login, config_path, library_dir)?;
        if let Err(err) = self.write_line(phone) {
            self.cancel();
            return Err(err);
        }
        self.waiting_code = true;
        Ok(())
    }

    /// Send the confirmation code and (optionally) the 2FA password.
    pub fn submit_login_code(&mut self, code: &str, password: &str) -> Result<(), String> {
        let code = code.trim();
        if code.is_empty() {
            return Err("Введите код из Telegram".to_string());
        }
        if self.job.as_ref().map(|job| job.kind) != Some(JobKind::Login) {
            return Err("Сначала запросите код".to_string());
        }
        self.write_line(code)?;
        // Empty line is harmless when 2FA is not enabled (the process has
        // already exited or ignores stdin after login).
        self.write_line(password.trim())?;
        self.waiting_code = false;
        Ok(())
    }

    fn write_line(&mut self, line: &str) -> Result<(), String> {
        let Some(job) = self.job.as_mut() else {
            return Err("Процесс sync не запущен".to_string());
        };
        let Some(stdin) = job.stdin.as_mut() else {
            return Err("Ввод в процесс sync закрыт".to_string());
        };
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|err| format!("Не удалось передать данные в sync: {err}"))
    }

    pub fn start_check(&mut self, config_path: &Path, library_dir: &Path) -> Result<(), String> {
        self.start(JobKind::Check, config_path, library_dir)
    }

    pub fn start_sync(&mut self, config_path: &Path, library_dir: &Path) -> Result<(), String> {
        self.start(JobKind::Sync, config_path, library_dir)
    }

    pub fn cancel(&mut self) {
        if let Some(mut job) = self.job.take() {
            let _ = job.child.kill();
            let _ = job.child.wait();
            self.status = Some((format!("{} отменена", job.kind.label()), true));
        }
        self.waiting_code = false;
    }

    /// Poll the child process. Returns `Some((kind, success))` when a job has
    /// just finished (the caller may reload the library after a sync).
    pub fn poll(&mut self) -> Option<(JobKind, bool)> {
        let mut finished: Option<(JobKind, bool)> = None;
        if let Some(job) = self.job.as_ref() {
            let pending: Vec<String> = {
                let mut guard = job.lines.lock().unwrap_or_else(|e| e.into_inner());
                guard.drain(..).collect()
            };
            for line in pending {
                self.log.push_back(line);
                while self.log.len() > MAX_LOG_LINES {
                    self.log.pop_front();
                }
            }
        }
        let mut exit_code: Option<Option<i32>> = None;
        if let Some(job) = self.job.as_mut() {
            match job.child.try_wait() {
                Ok(Some(status)) => {
                    exit_code = Some(status.code());
                    job.exit = status.code();
                }
                Ok(None) => {}
                Err(err) => {
                    exit_code = Some(Some(-1));
                    let _ = err;
                }
            }
        }
        if let Some(code) = exit_code {
            if let Some(job) = self.job.take() {
                // Drain any last lines written before exit.
                let pending: Vec<String> = {
                    let mut guard = job.lines.lock().unwrap_or_else(|e| e.into_inner());
                    guard.drain(..).collect()
                };
                for line in pending {
                    self.log.push_back(line);
                    while self.log.len() > MAX_LOG_LINES {
                        self.log.pop_front();
                    }
                }
                let success = code == Some(0);
                let message = match (job.kind, success) {
                    (JobKind::Login, true) => "Вход выполнен — сессия сохранена".to_string(),
                    (JobKind::Login, false) => {
                        "Вход не завершён — проверьте код/пароль и журнал ниже".to_string()
                    }
                    (JobKind::Check, true) => "Соединение установлено, каналы доступны".to_string(),
                    (JobKind::Check, false) => {
                        "Проверка не удалась — нужен вход или проверьте api_id/api_hash и канал"
                            .to_string()
                    }
                    (JobKind::Sync, true) => "Синхронизация завершена".to_string(),
                    (JobKind::Sync, false) => {
                        "Синхронизация завершилась с ошибкой — подробности в журнале".to_string()
                    }
                };
                self.status = Some((message, !success));
                self.waiting_code = false;
                finished = Some((job.kind, success));
            }
        }
        finished
    }
}

fn spawn_reader<R: std::io::Read + Send + 'static>(reader: R, lines: Arc<Mutex<VecDeque<String>>>) {
    thread::spawn(move || {
        let reader = BufReader::new(reader);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut guard = lines.lock().unwrap_or_else(|e| e.into_inner());
            guard.push_back(trimmed.to_string());
            if guard.len() > MAX_LOG_LINES {
                guard.pop_front();
            }
        }
    });
}
