#![forbid(unsafe_code)]
#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
//! minispot player: offline desktop music player (egui + rodio).
//!
//! The player reads the local `index.json` written by `sync`/importers and
//! stores the user profile (playlists, likes, history, playback position,
//! volume, theme) in `user_data.json`. Network access happens only when the
//! user explicitly imports a link, searches with AI or asks AI to categorise
//! the library.

mod ai_state;
mod app;
mod audio;
mod audio_fx;
mod covers;
mod decoder;
mod icons;
mod imports;
mod mpris;
mod settings;
mod streaming;
mod telegram_ui;
mod theme;
mod ui;

use std::path::PathBuf;

use eframe::egui::viewport::IconData;
use eframe::egui::ViewportBuilder;
use log::{error, info};

const ICON_BYTES: &[u8] = include_bytes!("../../../assets/icon.png");

struct Cli {
    library: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    config: PathBuf,
}

fn print_help() {
    println!(
        "minispot player — офлайн-плеер для библиотеки minispot\n\n\
         ИСПОЛЬЗОВАНИЕ:\n    player [--config <FILE>] [--library <DIR>] [--data-dir <DIR>]\n\n\
         ОПЦИИ:\n    \
         --config <FILE>    путь к config.toml (по умолчанию ./config.toml)\n    \
         --library <DIR>    директория библиотеки с index.json (по умолчанию из\n\
         \x20                  config.toml или ./library / MINISPOT_LIBRARY)\n    \
         --data-dir <DIR>   директория профиля user_data.json (по умолчанию системная\n\
         \x20                  или переменная окружения MINISPOT_DATA_DIR)\n    \
         -h, --help         показать эту справку\n\n\
         ГОРЯЧИЕ КЛАВИШИ:\n    \
         Space — играть/пауза, ←/→ — перемотка на 5 с, ↑/↓ — громкость,\n    \
         N — следующий трек, P — предыдущий, Esc — выйти из полноэкранного вида,\n    \
         / или Ctrl+F — поиск по библиотеке"
    );
}

fn parse_args() -> Result<Option<Cli>, String> {
    let mut cli = Cli {
        library: None,
        data_dir: None,
        config: PathBuf::from("config.toml"),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--library" | "-l" => {
                let value = args
                    .next()
                    .ok_or_else(|| "для --library требуется путь".to_string())?;
                cli.library = Some(PathBuf::from(value));
            }
            "--data-dir" => {
                let value = args
                    .next()
                    .ok_or_else(|| "для --data-dir требуется путь".to_string())?;
                cli.data_dir = Some(PathBuf::from(value));
            }
            "--config" | "-c" => {
                let value = args
                    .next()
                    .ok_or_else(|| "для --config требуется путь".to_string())?;
                cli.config = PathBuf::from(value);
            }
            "--help" | "-h" => {
                print_help();
                return Ok(None);
            }
            other => return Err(format!("неизвестный аргумент: {other} (см. --help)")),
        }
    }
    Ok(Some(cli))
}

fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", "minispot")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".minispot"))
}

fn load_icon() -> IconData {
    match image::load_from_memory(ICON_BYTES) {
        Ok(image) => {
            let rgba = image.to_rgba8();
            let (width, height) = rgba.dimensions();
            IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        }
        Err(err) => {
            error!("не удалось декодировать иконку окна: {err}");
            // Fallback: 32x32 accent square.
            let mut rgba = Vec::with_capacity(32 * 32 * 4);
            for _ in 0..32 * 32 {
                rgba.extend_from_slice(&[0x1D, 0xB9, 0x54, 0xFF]);
            }
            IconData {
                rgba,
                width: 32,
                height: 32,
            }
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_millis()
        .init();

    let cli = match parse_args() {
        Ok(Some(cli)) => cli,
        Ok(None) => return,
        Err(err) => {
            eprintln!("player: {err}");
            std::process::exit(2);
        }
    };

    let config_dir = cli
        .config
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let config = minispot_core::Config::load_or_default(&cli.config).unwrap_or_default();
    let library_dir = cli
        .library
        .or_else(|| std::env::var_os("MINISPOT_LIBRARY").map(PathBuf::from))
        .unwrap_or_else(|| config.resolve_paths(&config_dir).library_dir);
    let data_dir = cli
        .data_dir
        .or_else(|| std::env::var_os("MINISPOT_DATA_DIR").map(PathBuf::from))
        .unwrap_or_else(default_data_dir);

    info!(
        "minispot player {} | библиотека: {} | профиль: {} | конфиг: {}",
        env!("CARGO_PKG_VERSION"),
        library_dir.display(),
        data_dir.display(),
        cli.config.display()
    );

    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(load_icon())
            .with_title("minispot")
            .with_app_id("minispot"),
        ..Default::default()
    };

    let result = eframe::run_native(
        "minispot",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                library_dir.clone(),
                data_dir.clone(),
                cli.config.clone(),
                config_dir.clone(),
            )))
        }),
    );
    if let Err(err) = result {
        error!("не удалось запустить окно: {err}");
        eprintln!("player: не удалось запустить окно: {err}");
        std::process::exit(1);
    }
}
