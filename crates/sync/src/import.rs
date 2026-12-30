//! `sync import`: перенос библиотеки из другого сервиса.
//!
//! Источники: `import_manifest.json`, Exportify CSV или ссылка на
//! плейлист/альбом (Spotify, YouTube Music, SoundCloud, VK, Яндекс.Музыка).
//! Каждый трек ищется и скачивается через yt-dlp, после чего добавляется в
//! `index.json`, а плейлисты — в `user_data.json`.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args;
use minispot_core::config::default_data_dir;
use minispot_core::import::{load_any_manifest, ManifestEntry};
use minispot_core::{unix_now, Config, Index, UserData};
use minispot_importers::library::{id_for_entry, resolved_from_entry};
use minispot_importers::{
    download_entry_to_library, resolve_url, track_id_for, ImporterConfig, ResolvedTrack,
};

#[derive(Debug, Args)]
pub struct ImportArgs {
    /// JSON-манифест вида [{source,title,artist,album,duration,playlist}]
    #[arg(long, value_name = "FILE")]
    manifest: Option<PathBuf>,

    /// CSV-файл Exportify (или простой title,artist,album,duration)
    #[arg(long, value_name = "FILE")]
    csv: Option<PathBuf>,

    /// Ссылка на плейлист/альбом/трек (Spotify, YTM, SoundCloud, VK, Яндекс)
    #[arg(long, value_name = "URL")]
    url: Option<String>,

    /// Название плейлиста для всех импортируемых треков (переопределяет manifest)
    #[arg(long, value_name = "NAME")]
    playlist: Option<String>,

    /// Переопределить library_dir из конфига
    #[arg(long, value_name = "DIR")]
    library: Option<PathBuf>,

    /// Путь к user_data.json (по умолчанию <data dir>/user_data.json)
    #[arg(long, value_name = "FILE")]
    user_data: Option<PathBuf>,

    /// Импортировать не более N треков
    #[arg(long, value_name = "N")]
    limit: Option<usize>,
}

fn resolve_library(config: &Config, config_path: &Path, override_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_dir {
        return if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(dir)
        };
    }
    let config_dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let paths = config.resolve_paths(config_dir);
    paths.library_dir
}

fn playlist_entries_from_url(
    url: &str,
    importer_config: &ImporterConfig,
) -> Result<Vec<ManifestEntry>> {
    let resolved = resolve_url(url, importer_config)?;
    let mut entries = Vec::new();
    if resolved.is_collection() {
        let playlist = resolved.title.trim().to_string();
        for entry in &resolved.entries {
            entries.push(manifest_from_resolved(entry, Some(playlist.clone())));
        }
    } else {
        entries.push(manifest_from_resolved(&resolved, None));
    }
    Ok(entries)
}

fn manifest_from_resolved(track: &ResolvedTrack, playlist: Option<String>) -> ManifestEntry {
    ManifestEntry {
        source: if track.source_url.is_empty() {
            track.source.clone()
        } else {
            track.source_url.clone()
        },
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration: track.duration,
        playlist,
    }
}

fn load_entries(args: &ImportArgs, importer_config: &ImporterConfig) -> Result<Vec<ManifestEntry>> {
    let sources = [
        args.manifest.is_some(),
        args.csv.is_some(),
        args.url.is_some(),
    ];
    if sources.iter().filter(|set| **set).count() != 1 {
        bail!("Укажите ровно один источник: --manifest <file>, --csv <file> или --url <ссылка>");
    }
    if let Some(path) = &args.manifest {
        let manifest = load_any_manifest(path, args.playlist.as_deref())
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        Ok(manifest)
    } else if let Some(path) = &args.csv {
        let manifest = load_any_manifest(path, args.playlist.as_deref())
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        Ok(manifest)
    } else if let Some(url) = &args.url {
        let entries = playlist_entries_from_url(url.trim(), importer_config)?;
        if let Some(playlist) = args
            .playlist
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            return Ok(entries
                .into_iter()
                .map(|entry| ManifestEntry {
                    playlist: Some(playlist.to_string()),
                    ..entry
                })
                .collect());
        }
        Ok(entries)
    } else {
        Ok(Vec::new())
    }
}

fn playlist_id_for(name: &str) -> String {
    format!("pl_import_{}", &track_id_for(name)[4..])
}

fn ensure_playlist(user: &mut UserData, name: &str) -> String {
    if let Some(existing) = user.playlists.iter().find(|p| p.name == name) {
        return existing.id.clone();
    }
    let mut id = playlist_id_for(name);
    let mut suffix = 1;
    while user.playlist(&id).is_some() {
        id = format!("{}_{suffix}", playlist_id_for(name));
        suffix += 1;
    }
    if let Err(err) = user.create_playlist(id.clone(), name, unix_now()) {
        eprintln!("не удалось создать плейлист «{name}»: {err}");
    }
    id
}

pub fn run(config_path: &Path, args: &ImportArgs) -> Result<()> {
    let config = Config::load(config_path).map_err(anyhow::Error::msg)?;
    let library_dir = resolve_library(&config, config_path, args.library.as_deref());
    let user_data_path = args
        .user_data
        .clone()
        .unwrap_or_else(|| default_data_dir().join("user_data.json"));
    let importer_config = ImporterConfig::from_import_config(&config.import);

    if let Err(err) = minispot_importers::yt_dlp_version(&importer_config) {
        bail!("{err}");
    }

    let mut entries = load_entries(args, &importer_config)?;
    if let Some(limit) = args.limit {
        entries.truncate(limit);
    }
    if entries.is_empty() {
        println!("Нет треков для импорта.");
        return Ok(());
    }

    std::fs::create_dir_all(&library_dir)
        .with_context(|| format!("не удалось создать {}", library_dir.display()))?;
    let index_path = library_dir.join("index.json");
    let mut index = Index::load(&index_path).unwrap_or_default();
    let mut user =
        UserData::load_or_default(&user_data_path).map_err(|err| anyhow::anyhow!("{err}"))?;

    let total = entries.len();
    let mut added = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    println!(
        "Импорт библиотеки: {} треков → {} (профиль {})",
        total,
        library_dir.display(),
        user_data_path.display()
    );

    for (position, entry) in entries.iter().enumerate() {
        let number = position + 1;
        let label = entry.match_query();
        let label = if label.is_empty() {
            entry.title.clone()
        } else {
            label
        };
        if !entry.is_valid() {
            println!("[{number}/{total}] пропуск: пустые название и исполнитель");
            skipped += 1;
            continue;
        }
        let resolved = resolved_from_entry(entry);
        let playlist_name = entry.playlist_name().map(str::to_string);
        let playlist_id = playlist_name
            .as_deref()
            .map(|name| ensure_playlist(&mut user, name));

        // Fast dedup before downloading: same source URL already in library.
        if let Some(existing) = index.find_by_source_url(&resolved.source_url) {
            println!(
                "[{number}/{total}] уже есть: {label} → {}",
                existing.display_title()
            );
            if let (Some(pid), Some(existing)) = (playlist_id.as_deref(), Some(existing.id.clone()))
            {
                let _ = user.add_to_playlist(pid, &existing);
            }
            skipped += 1;
            continue;
        }

        let id = id_for_entry(entry);
        print!("[{number}/{total}] скачиваем: {label} … ");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let mut last_percent = 255u8;
        let result =
            download_entry_to_library(&importer_config, entry, &library_dir, &id, &mut |percent| {
                // Progress is printed on one line for interactive terminals.
                if percent >= last_percent.saturating_add(25) || percent == 100 {
                    last_percent = percent;
                    print!("\r[{number}/{total}] скачиваем: {label} … {percent}%");
                    let _ = std::io::stdout().flush();
                }
            });
        println!();
        let imported = match result {
            Ok(imported) => imported,
            Err(err) => {
                println!("[{number}/{total}] ошибка: {label}: {err:#}");
                failed += 1;
                continue;
            }
        };

        // Dedup by content hash / source URL after download.
        if let Some(existing) = imported
            .track
            .content_hash
            .as_deref()
            .and_then(|hash| index.find_by_hash(hash))
            .or_else(|| index.find_by_source_url(&resolved.source_url))
        {
            let existing_id = existing.id.clone();
            println!(
                "[{number}/{total}] дубликат по хешу/ссылке: {label} → {}",
                existing.display_title()
            );
            let _ = std::fs::remove_file(&imported.audio_path);
            if let (Some(pid), Some(existing_id)) = (playlist_id.as_deref(), Some(existing_id)) {
                let _ = user.add_to_playlist(pid, &existing_id);
            }
            skipped += 1;
            continue;
        }

        let track_id = imported.track.id.clone();
        let track_title = imported.track.display_title().to_string();
        let track_artist = imported.track.display_artist().to_string();
        index.upsert(imported.track);
        index
            .save(&index_path)
            .map_err(|err| anyhow::anyhow!("не удалось сохранить index.json: {err}"))?;
        if let Some(pid) = playlist_id.as_deref() {
            let _ = user.add_to_playlist(pid, &track_id);
        }
        user.save(&user_data_path)
            .map_err(|err| anyhow::anyhow!("не удалось сохранить user_data.json: {err}"))?;
        let match_note = if imported.is_match {
            " (match с YouTube)"
        } else {
            ""
        };
        println!("[{number}/{total}] + {track_artist} — {track_title}{match_note}");
        added += 1;
    }

    // Persist even if the last entries were skipped, so new playlists exist.
    if let Err(err) = user.save(&user_data_path) {
        eprintln!("не удалось сохранить user_data.json: {err}");
    }
    println!(
        "Готово: добавлено {added}, пропущено/уже было {skipped}, ошибок {failed} (всего {total})."
    );
    Ok(())
}
