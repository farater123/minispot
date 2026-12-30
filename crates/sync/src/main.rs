//! `sync` — downloads audio from a Telegram channel into the local library.
//!
//! Uses a user account (MTProto via grammers), never a bot. The library format
//! is shared with the player through `minispot-core`.

#![forbid(unsafe_code)]

mod config;
mod dedup;
mod import;
mod logging;
mod metadata;
mod session;
mod telegram;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueHint};
use tracing::{error, info, warn};

use crate::config::{Config, Paths};
use crate::session::FileSession;

#[derive(Debug, Parser)]
#[command(
    name = "sync",
    version,
    about = "Синхронизация музыки из Telegram-канала в локальную библиотеку minispot"
)]
struct Cli {
    /// Путь к config.toml
    #[arg(long, global = true, value_name = "FILE", value_hint = ValueHint::FilePath, default_value = "config.toml")]
    config: PathBuf,

    /// Подкоманда (например, `import` для переноса библиотеки)
    #[command(subcommand)]
    command: Option<Command>,

    /// Синхронизировать один раз и выйти (режим по умолчанию)
    #[arg(long, conflicts_with = "daemon")]
    once: bool,

    /// Работать постоянно, проверяя канал каждые interval_sec секунд
    #[arg(long, conflicts_with = "once")]
    daemon: bool,

    /// Принудительный вход по телефону/коду/2FA (текущая сессия сохраняется в .bak)
    #[arg(long, conflicts_with = "import_telethon_session")]
    login: bool,

    /// Проверить соединение, авторизацию и доступность каналов без скачивания
    #[arg(long, conflicts_with_all = ["daemon", "login", "import_telethon_session"])]
    check: bool,

    /// Импортировать существующую Telethon-сессию (SQLite) в сессию grammers
    #[arg(long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    import_telethon_session: Option<PathBuf>,

    /// Переопределить канал из конфига (@username или ссылка)
    #[arg(long, value_name = "CHANNEL")]
    channel: Option<String>,

    /// Переопределить library_dir из конфига
    #[arg(long, value_name = "DIR", value_hint = ValueHint::DirPath)]
    library: Option<PathBuf>,

    /// Сколько последних сообщений канала просматривать за проход
    #[arg(long, value_name = "N")]
    limit: Option<usize>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Перенести библиотеку из другого сервиса (manifest.json, Exportify CSV или ссылка)
    Import(import::ImportArgs),
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    let config_path = &cli.config;
    if let Some(Command::Import(args)) = &cli.command {
        return import::run(config_path, args);
    }
    let mut config = Config::load(config_path).map_err(anyhow::Error::msg)?;
    if let Some(channel) = &cli.channel {
        config.telegram.channel = channel.clone();
    }
    if let Some(limit) = cli.limit {
        if limit == 0 {
            bail!("--limit должен быть больше нуля");
        }
        config.telegram.scan_limit = Some(limit);
    }
    config.validate().map_err(anyhow::Error::msg)?;

    let config_dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut paths = config.resolve_paths(config_dir);
    if let Some(library) = &cli.library {
        paths.library_dir = if library.is_absolute() {
            library.clone()
        } else {
            std::env::current_dir()
                .context("не удалось определить текущую директорию")?
                .join(library)
        };
    }

    logging::init(&paths.log_file, paths.max_log_bytes)?;
    info!(
        "minispot sync {} | канал: {} | библиотека: {} | сессия: {}",
        env!("CARGO_PKG_VERSION"),
        config.telegram.channel,
        paths.library_dir.display(),
        paths.session_path.display()
    );

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("не удалось создать tokio runtime")?;
    runtime.block_on(run(cli, config, paths))
}

async fn run(cli: Cli, config: Config, paths: Paths) -> Result<()> {
    // Forced re-login: keep the old session as a backup, then start clean.
    if cli.login && paths.session_path.exists() {
        let backup = paths.session_path.with_extension("bak");
        if backup.exists() {
            std::fs::remove_file(&backup)
                .with_context(|| format!("не удалось удалить старый бэкап {}", backup.display()))?;
        }
        std::fs::rename(&paths.session_path, &backup)
            .with_context(|| format!("не удалось сохранить бэкап сессии {}", backup.display()))?;
        info!("старая сессия сохранена в {}", backup.display());
    }

    if let Some(telethon_path) = &cli.import_telethon_session {
        if paths.session_path.exists() && !cli.login {
            info!(
                "сессия {} уже существует — импорт Telethon пропущен (используйте --login, чтобы пересоздать)",
                paths.session_path.display()
            );
        } else {
            FileSession::import_telethon(telethon_path, &paths.session_path).with_context(
                || {
                    format!(
                        "не удалось импортировать Telethon-сессию {}",
                        telethon_path.display()
                    )
                },
            )?;
            info!(
                "Telethon-сессия импортирована в {}",
                paths.session_path.display()
            );
        }
    }

    let session = Arc::new(FileSession::open(&paths.session_path)?);
    let proxy = config.proxy_url();
    if let Some(proxy) = &proxy {
        info!("используем SOCKS5-прокси {proxy}");
    }
    let (client, runner_task) =
        telegram::spawn_client(config.telegram.api_id, proxy, Arc::clone(&session));

    let result = run_with_client(&cli, &config, &paths, &client).await;

    // Graceful shutdown of the sender pool.
    client.disconnect();
    let _ = tokio::time::timeout(Duration::from_secs(5), runner_task).await;
    result
}

async fn run_with_client(
    cli: &Cli,
    config: &Config,
    paths: &Paths,
    client: &grammers_client::Client,
) -> Result<()> {
    if cli.check
        && !client
            .is_authorized()
            .await
            .context("проверка авторизации")?
    {
        bail!("сессия не авторизована — выполните вход в Telegram (sync --login)");
    }
    telegram::ensure_authorized(client, &config.telegram.api_hash).await?;
    let channels = config.telegram.all_channels();
    if channels.is_empty() {
        bail!("не указан ни один канал");
    }
    let mut peers = Vec::with_capacity(channels.len());
    for channel in &channels {
        let peer = telegram::resolve_channel(client, channel).await?;
        info!("канал найден: {channel}");
        peers.push(peer);
    }
    if cli.check {
        println!(
            "Соединение установлено, сессия авторизована, каналов доступно: {}",
            peers.len()
        );
        return Ok(());
    }
    info!("начинаем синхронизацию ({} канал(ов))", peers.len());

    if !cli.daemon {
        for peer in peers {
            telegram::sync_library(client, peer, paths).await?;
        }
        return Ok(());
    }

    let interval = Duration::from_secs(config.telegram.interval_sec);
    info!(
        "daemon-режим: интервал {} c (Ctrl-C для выхода)",
        config.telegram.interval_sec
    );
    loop {
        for (index, channel) in channels.iter().enumerate() {
            let peer = match telegram::resolve_channel(client, channel).await {
                Ok(peer) => peer,
                Err(err) => {
                    error!("канал {channel} недоступен: {err:#}");
                    continue;
                }
            };
            let _ = index;
            match telegram::sync_library(client, peer, paths).await {
                Ok(stats) => info!(
                    "проход по {channel} завершён: +{} новых, {} уже было, {} дубликатов, {} ошибок",
                    stats.added, stats.existing, stats.duplicates, stats.failed
                ),
                Err(err) => {
                    error!("ошибка синхронизации {channel}: {err:#}");
                    if !client.is_authorized().await.unwrap_or(false) {
                        warn!("сессия не авторизована — потребуется повторный вход");
                    }
                }
            }
        }
        if telegram::wait_for_tick(interval).await {
            info!("получен сигнал остановки, выходим");
            break;
        }
    }
    Ok(())
}
