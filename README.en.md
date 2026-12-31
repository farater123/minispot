# minispot

A minimalist desktop music player for a local library, with Telegram sync,
link import, online streaming and optional AI features.

[Русская версия](README.md) · [FAQ](FAQ.md) · [Privacy](PRIVACY.md) ·
[Disclaimer](DISCLAIMER.md) · [Changelog](CHANGELOG.md) ·
[Android app](android/README.md)

## Crates

| Crate | Purpose |
|-------|---------|
| `crates/core` | Shared types: tracks, `index.json`, playlists, queue, search, `user_data.json`, sectioned `config.toml`, categories, AI client, recommendations |
| `crates/sync` | Telegram MTProto sync CLI (user account) and `import` subcommand |
| `crates/importers` | Unified `yt-dlp` wrapper (search/resolve/download/stream/update), Spotify, library downloads, tags, hashes, index rebuild |
| `crates/player` | `egui`/`eframe` + `rodio`/`symphonia` player; network only on explicit user action |

## Features

**Player**

- Library with fuzzy search and sorting, queue, playlists, favourites, history.
- Playback of mp3, flac, ogg/vorbis, wav, m4a (AAC/ALAC), webm/opus, mkv with a
  custom streaming `symphonia` decoder, exact seek and lazy file reads.
- Play/pause, next/prev, seek, volume, shuffle, repeat, crossfade, ReplayGain.
- **Shuffle**: the “Shuffle” button in the library/playlist/favourites/history
  shuffles the whole visible list, starts the first track of the shuffled queue
  and enables shuffle mode. Next/Prev follow the shuffled order without repeats
  until the list is exhausted; pressing it again (“Shuffled”) turns shuffle off,
  keeps the current track and restores the source order. Works correctly with
  repeat off/all/one; the state is shown in the mini player, full-screen view
  and queue panel.
- **Row click**: the whole track row is clickable in the library, favourites,
  history, playlists, queue, search, recommendations and YouTube search — a
  click plays that track (or toggles the current one), buttons inside the row
  do not trigger the row, right-click opens the context menu, and playlist
  drag-and-drop still works.
- Mini player and full-screen view, dark/light/system theme, accents, UI scale.
- MPRIS (Linux) / SMTC (Windows) and hotkeys
  (`Space`, `←`/`→`, `↑`/`↓`, `N`/`P`, `/`/`Ctrl+F`, `Esc`).
- Online streaming: `yt-dlp` resolves a direct audio URL, the file is downloaded
  into `cache/streams/`, playback starts after ~256 KiB, LRU cleanup follows
  `[import] cache_limit_mb`, HTTP 403 is retried. The player bar shows buffering
  and offers “Save” to add the track to the library.

**Telegram (`sync` and Settings → Telegram)**

- User-account login: phone → code → 2FA; the session file is stored with `0600`.
- Login, connection check, sync and logout right from the UI (a child `sync`
  process, no terminal needed); “Log out” deletes the session file.
- Multiple channels (`channel` + `channels`), public `@username` and private
  invite links, `--check`, `--login`, `--daemon`, `--import-telethon-session`.
- Deduplication by `tg_msg_id` and SHA-256, tags/covers via `lofty`, log rotation,
  SOCKS5 proxy, `scan_limit`.

**Import and yt-dlp**

- “Import” screen: link/playlist preview with checkboxes, download queue with
  progress, Spotify YouTube-match warning.
- “Import library” screen and `sync import`: Spotify CSV/link, YouTube Music,
  SoundCloud, VK, Yandex Music, `import_manifest.json`, playlist creation.
- “Search YouTube” screen: direct `yt-dlp` search (no local library), online
  playback or download into the library.
- Unified `yt-dlp` wrapper: search, resolve, download, `stream_url`, version
  check, `yt-dlp -U`, max 2 concurrent processes, timeouts, clear errors.
- `yt-dlp` is **not bundled**. The “Download yt-dlp” button fetches the official
  binary from GitHub into the user data folder only when clicked; a manual path
  can be set in `[import] yt_dlp` or Settings → Import.

**AI (provider-agnostic)**

- Providers: `tooken`, `openai`, `openrouter`, `ollama` (no key), `custom`;
  OpenAI-compatible `POST {base_url}/chat/completions`, connection check.
- Key from `api_key_env` (wins) or `api_key`; masked in logs/UI
  (`tc_live_***`, `sk-***`); HTTP 402/balance and key errors handled.
- **AI categorisation**: genre/mood/language/era/custom categories, batches of
  20–50 tracks (only `track_id`, title, artist), `library/categories.json`,
  cache, auto-playlists, re-run.
- **AI search goes straight to the internet**: the LLM suggests up to 6 queries,
  `yt-dlp` searches YouTube (up to ~15 deduplicated candidates); the local
  library is not used. Without a key or on AI failure it falls back to plain
  YouTube search.
- YouTube candidates can be played online or downloaded into the library.

**Recommendations**

- Local shelves: “Because you listened to <artist>”, “Long time no listen”,
  “Mood”, “New for you”.
- Online YouTube shelves: “Because you listened to <artist>”, “Similar to
  <current track>” (radio), “Mood: <mood>”, “New for you”. The taste profile is
  built locally (top artists, genres/moods from AI tags, top tracks); an update
  sends 3–5 anonymous queries (`<artist> mix/similar`, `<genre> <mood> music`,
  track radio) via `yt-dlp search` (`ytsearch10` flat-json). Candidates are
  filtered (already in library, played within 24 h, <30 s / >15 min, duplicates)
  and ranked by `0.5*content_sim + 0.3*popularity + 0.2*novelty`; cards show
  cover, title, author and duration, click streams online, “Download” queues an
  import.
- Signals: history, likes, playlists, categories, skips. History and likes are
  never uploaded.
- Cache `library/cache/recs.json` (TTL `refresh_hours`, 6–12 h, default 6),
  “Refresh” button, spinner with progress and “Cancel”, offline fallback with a
  note (cached + local shelves), settings for on/off, external candidates, TTL
  and reset. If `yt-dlp` is missing, a hint explains how to download it.

**Settings and data**

- `config.toml` sections: `[telegram]`, `[import]`, `[ai]`, `[ui]`,
  `[recommendations]`; legacy flat Telegram keys migrate automatically.
- UI editing: Telegram, Import, AI, Appearance, Player, Recommendations, Data
  (clear caches, rebuild `index.json`, export/import `user_data.json`).

## Android app

A standalone Android 8+ app (arm64-v8a) in `android/`: Kotlin + Jetpack Compose
(Material 3), Media3 ExoPlayer/MediaSessionService, Room, DataStore +
EncryptedSharedPreferences, OkHttp, WorkManager, Coil, Chaquopy (Python 3.11:
Telethon, yt-dlp, mutagen, requests). No server or PC required.

- **Library and player**: covers, fuzzy search, sorting, favourites, history,
  playlists with drag-and-drop, queue, shuffle/repeat, mini and full-screen
  player, notification, position persistence, 512 MB LRU stream cache.
- **Telegram**: user-account login (api_id/api_hash/phone/code/2FA), channel
  selection, sync, logout with session removal; session in
  `filesDir/tg/session.db`; periodic WorkManager sync (Wi-Fi only, battery not
  low).
- **yt-dlp**: search (YouTube/YT Music/SoundCloud/VK), stream, download, import
  by link/playlist, CSV library import (Spotify/Yandex/VK/SC/YTM) with matching,
  zipapp self-update in `filesDir/pylib` (no APK reinstall).
- **AI**: `tooken|openai|openrouter|ollama|custom`, key only in
  EncryptedSharedPreferences, connection check, batch categorization (30 tracks),
  description search (local candidates + yt-dlp).
- **Recommendations**: local shelves and online candidates via yt-dlp search,
  scoring, 3–24 h cache (default 6 h), offline fallback marked as cached.
- **Privacy**: no telemetry/ads, signed URLs are never logged,
  `allowBackup="false"`, no keys/sessions/music inside the APK.

Build (JDK 17, Android SDK platform 34, build-tools 34.0.0):

```bash
cd android
echo "sdk.dir=/path/to/android-sdk" > local.properties
./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug
./gradlew :app:assembleRelease   # R8, arm64-v8a, signing from env/CI secrets
```

Release APK: `minispot-android-1.0.0.apk` (~27 MB). Details — install, Telegram/AI
setup, permissions, battery, FAQ, disclaimer, data deletion and the on-device
checklist — are in [android/README.md](android/README.md) (Russian).

## Build

Requires Rust 1.78+ (edition 2021). Linux system packages:

- `pkg-config`, `libasound2-dev` (ALSA);
- `libxkbcommon-dev`, `libx11-dev`, `libxcb1-dev`, `libxrandr-dev`, `libxi-dev`,
  `libxcursor-dev`, `libgl1-mesa-dev`, `libdbus-1-dev` (window/OpenGL).

```bash
cargo build --release
# binaries: target/release/player and target/release/sync
./scripts/install.sh   # ~/.local/bin/minispot-player, minispot-sync, .desktop
```

## Run

```bash
./target/release/player --config config.toml --library ./library
./target/release/sync --config config.toml --once
./target/release/sync --config config.toml --daemon
```

`player` options: `--config FILE`, `--library DIR` (or `MINISPOT_LIBRARY`),
`--data-dir DIR` (or `MINISPOT_DATA_DIR`), `--help`.

`sync` options: `--config FILE`, `--login`, `--check`, `--channel @name`,
`--library DIR`, `--limit N`, `--import-telethon-session FILE`, `import` command.

### config.toml

Copy `config.example.toml` to `config.toml` in the user data folder
(Linux: `~/.config/minispot/`, Windows: `%APPDATA%\minispot\`) or next to the
binary. All sections are optional. See `config.example.toml` for every field.

**Never commit `config.toml`, session files, `library/` or logs.**
`config.example.toml` contains placeholders only.

### Library layout

```
library/
├── index.json
├── audio/<id>.<ext>
├── covers/<id>.<ext>
└── cache/
    ├── recs.json
    └── streams/<id>.<ext>
```

## AI providers

| Provider | Default base_url | Default model |
|----------|------------------|---------------|
| `tooken` | `https://tooken.club/v1` | `deepseek-v4.1-flash-1214` |
| `openai` | `https://api.openai.com/v1` | `gpt-4o-mini` |
| `openrouter` | `https://openrouter.ai/api/v1` | `openai/gpt-4o-mini` |
| `ollama` | `http://localhost:11434/v1` | `llama3.2` |
| `custom` | set manually | set manually |

`base_url` must be HTTPS; plain HTTP is allowed only for localhost (Ollama).
Set the key via `api_key_env` (preferred) or `api_key` in the local `config.toml`.
Extra key profiles: `[[ai.keys]]`.

## Release and privacy

```bash
./scripts/ci.sh                     # fmt + clippy -D warnings + tests
./scripts/check-release.sh          # repo and artifacts: no secrets/music
./scripts/build-linux-release.sh    # dist/: tar.gz and .deb
```

- Release artifacts never contain `library/`, `cache/`, `session*`, `config.toml`,
  `user_data.json`, logs, music or `yt-dlp`.
- Windows: `scripts/package-windows.ps1` builds a zip and (if Inno Setup is
  installed) an `.exe` installer with shortcuts; see `scripts/minispot.iss`.
- GitHub Actions: `ci.yml` (fmt/clippy/test on Linux and Windows), `release.yml`
  (artifacts on `v*` tags) and `android.yml` (unit tests, lint and release APK;
  signing from `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
  `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD` secrets).
- The APK is checked by `scripts/check-release.sh` and CI: ≤ 80 MB, no
  `config.toml`, `user_data.json`, `session.db`, `library/` or audio files.
- Details: [PRIVACY.md](PRIVACY.md), [DISCLAIMER.md](DISCLAIMER.md),
  [FAQ.md](FAQ.md), [AUDIT.md](AUDIT.md).

## Quality and limitations

- `#![forbid(unsafe_code)]` in every crate; no `unwrap()`/`expect()` in runtime code.
- Tested: `index.json`, `user_data.json`, queue, playlists, search, decoder/seek,
  engine, MPRIS, config (migration/masking), categories, AI replies/errors,
  recommendations, yt-dlp/Spotify, index rebuild, stream cache.
- **Tray icon is not implemented** (MPRIS/SMTC and hotkeys are used instead).
- Decoder: mp3, flac, ogg/vorbis, wav, mp4 (AAC/ALAC), webm/opus, mkv.
- Without `ffmpeg`, yt-dlp saves the best stream (m4a/webm/opus); mp3 128/192/320
  requires `ffmpeg`.
- Spotify does not provide audio: tracks are matched on YouTube and marked as match.
- Android: `./gradlew :app:testDebugUnitTest :app:lintDebug` are green, debug
  and release APKs build (27–47 MB); no device/emulator was available in the
  build environment, so on-device scenarios are listed in `android/README.md`.
- Clean-VM checks on Windows/Ubuntu/Debian and publishing a GitHub release require
  the respective environments; CI is configured to build artifacts automatically.

## License

MIT (see `LICENSE`). Disclaimer: [DISCLAIMER.md](DISCLAIMER.md).
