# minispot

Минималистичный десктопный плеер для локальной музыки с синхронизацией из
Telegram, импортом по ссылке, онлайн-прослушиванием и опциональным ИИ.

[English version](README.en.md) · [FAQ](FAQ.md) · [Приватность](PRIVACY.md) ·
[Дисклеймер](DISCLAIMER.md) · [Changelog](CHANGELOG.md) ·
[Android-приложение](android/README.md)

## Состав

| Крейт | Назначение |
|-------|------------|
| `crates/core` | Общие типы: трек, `index.json`, плейлисты, очередь, поиск, `user_data.json`, секционный `config.toml`, категории, ИИ-клиент, рекомендации |
| `crates/sync` | CLI-синхронизатор Telegram (MTProto, user-аккаунт) и подкоманда `import` |
| `crates/importers` | Единый `yt-dlp` (поиск/resolve/скачивание/поток/обновление), Spotify, скачивание в библиотеку, теги, хеши, пересборка индекса |
| `crates/player` | Плеер на `egui`/`eframe` + `rodio`/`symphonia`; сеть — только по явному действию пользователя |

## Возможности

**Плеер**

- Библиотека с fuzzy-поиском и сортировкой, очередь, плейлисты, избранное, история.
- Воспроизведение mp3, flac, ogg/vorbis, wav, m4a (AAC/ALAC), webm/opus, mkv —
  собственный потоковый декодер `symphonia` с точным seek и ленивым чтением.
- Play/pause, next/prev, seek, громкость, shuffle, repeat, кроссфейд,
  ReplayGain-нормализация.
- **Shuffle**: кнопка «Перемешать» в библиотеке/плейлисте/избранном/истории
  перемешивает весь отображаемый список, запускает первый трек перемешанной
  очереди и включает режим shuffle. Next/Prev идут по перемешанному порядку без
  повторов до исчерпания списка; повторное нажатие («Перемешано») выключает
  shuffle, сохраняя текущий трек и возвращая исходный порядок. Корректно
  работает с repeat off/all/one; состояние показывается в мини-плеере,
  полноэкранном виде и панели очереди.
- **Клик по строке**: вся строка трека кликабельна в библиотеке, избранном,
  истории, плейлистах, очереди, поиске, рекомендациях и YouTube-поиске — клик
  запускает этот трек (или ставит на паузу текущий), кнопки внутри строки не
  срабатывают как клик по строке, правый клик открывает контекстное меню,
  drag-and-drop в плейлистах сохранён.
- Мини-плеер и полноэкранный вид, тёмная/светлая/системная тема, акценты,
  масштаб интерфейса.
- MPRIS (Linux) / SMTC (Windows), горячие клавиши
  (`Space`, `←`/`→`, `↑`/`↓`, `N`/`P`, `/`/`Ctrl+F`, `Esc`).
- Онлайн-прослушивание: `yt-dlp` получает прямой аудиопоток, файл пишется в
  `cache/streams/`, воспроизведение стартует после ~256 КБ, LRU-очистка по
  `[import] cache_limit_mb`, повтор при HTTP 403. В плеере виден статус
  буферизации и кнопка «Сохранить» для добавления в библиотеку.

**Telegram (`sync` и Настройки → Telegram)**

- Вход по user-аккаунту: телефон → код → 2FA; сессия хранится с правами `0600`.
- Вход, проверка соединения, синхронизация и выход прямо из UI (дочерний
  процесс `sync`, без терминала); «Выйти» удаляет файл сессии.
- Несколько каналов (`channel` + `channels`), публичные `@username` и приватные
  инвайт-ссылки, `--check`, `--login`, `--daemon`, `--import-telethon-session`.
- Дедупликация по `tg_msg_id` и SHA-256, теги и обложки через `lofty`,
  ротация `sync.log`, SOCKS5-прокси, `scan_limit`.

**Импорт и yt-dlp**

- Экран «Импорт»: превью ссылки/плейлиста с чекбоксами, очередь загрузок с
  прогрессом, предупреждение о YouTube-match для Spotify.
- Экран «Импорт библиотеки» и `sync import`: Spotify CSV/ссылка, YouTube Music,
  SoundCloud, VK, Яндекс.Музыка, `import_manifest.json`, создание плейлистов.
- Экран «Искать в YouTube»: прямой поиск через `yt-dlp` (библиотека не
  используется), онлайн-прослушивание или скачивание в библиотеку.
- Единая обёртка `yt-dlp`: поиск, resolve, скачивание, `stream_url`, проверка
  версии, `yt-dlp -U`, ограничение параллельных процессов (2), таймауты,
  понятные ошибки.
- `yt-dlp` **не входит в релиз**. Кнопка «Скачать yt-dlp» загружает официальный
  бинарник с GitHub в папку данных пользователя только по нажатию; путь можно
  задать вручную в `[import] yt_dlp` или в Настройках → Импорт.

**ИИ (провайдер-агностичный)**

- Провайдеры: `tooken`, `openai`, `openrouter`, `ollama` (без ключа), `custom`;
  OpenAI-совместимый `POST {base_url}/chat/completions`, проверка соединения.
- Ключ из `api_key_env` (приоритет) или `api_key`; маскирование в логах/UI
  (`tc_live_***`, `sk-***`); обработка HTTP 402/баланса и ошибок ключа.
- **ИИ-категоризация**: жанр/настроение/язык/эпоха/кастомные категории,
  батчи 20–50 треков (только `track_id`, название, исполнитель),
  `library/categories.json`, кэш, автоплейлисты, повторный запуск.
- **ИИ-поиск сразу в интернете**: LLM предлагает до 6 поисковых запросов,
  `yt-dlp` ищет на YouTube (до ~15 кандидатов, дедуп по URL); локальная
  библиотека не участвует. Без ключа или при ошибке ИИ — обычный поиск YouTube.
- Кандидаты YouTube можно слушать онлайн или скачать в библиотеку.

**Рекомендации**

- Локальные полки: «Потому что вы слушали <artist>», «Давно не слушали»,
  «Под настроение», «Новое для вас».
- Онлайн-полки из YouTube: «Потому что вы слушали <артист>», «Похоже на
  <текущий трек>» (radio), «Под настроение <настроение>», «Новое для вас».
  Профиль вкуса строится локально (топ-артисты, жанры/настроения из `ai_tags`,
  топ-треки); на обновление уходит 3–5 анонимных запросов (`<артист> mix/similar`,
  `<жанр> <настроение> music`, radio по треку) через `yt-dlp search` (`ytsearch10`
  flat-json). Кандидаты фильтруются (уже в библиотеке, прослушано <24 ч,
  <30 с / >15 мин, дубли) и ранжируются `0.5*content_sim + 0.3*popularity +
  0.2*novelty`; карточки показывают обложку, название, автора и длительность,
  клик — онлайн-стрим, кнопка «Скачать» — в очередь импорта.
- Сигналы: история, лайки, плейлисты, категории, пропуски. История и лайки
  никуда не отправляются.
- Кэш `library/cache/recs.json` (TTL `refresh_hours`, 6–12 ч по умолчанию 6),
  кнопка «Обновить», спиннер с прогрессом и «Отмена», офлайн-фолбэк с пометкой
  (сохранённые полки + локальные полки), настройки вкл/выкл, внешние кандидаты,
  TTL и сброс. Если `yt-dlp` не найден — показывается подсказка, где его
  скачать.

**Настройки и данные**

- Секции `config.toml`: `[telegram]`, `[import]`, `[ai]`, `[ui]`,
  `[recommendations]`; старые плоские ключи Telegram мигрируют автоматически.
- Редактирование из UI: Telegram, Импорт, ИИ, Внешний вид, Плеер,
  Рекомендации, Данные (очистка кэша, пересборка `index.json`, экспорт/импорт
  `user_data.json`).

## Android-приложение

Автономное приложение для Android 8+ (arm64-v8a) в `android/`: Kotlin +
Jetpack Compose (Material 3), Media3 ExoPlayer/MediaSessionService, Room,
DataStore + EncryptedSharedPreferences, OkHttp, WorkManager, Coil, Chaquopy
(Python 3.11: Telethon, yt-dlp, mutagen, requests). Сервер/ПК не нужен.

- **Библиотека и плеер**: обложки, fuzzy-поиск, сортировка, избранное,
  история, плейлисты с drag-and-drop, очередь, shuffle/repeat, мини- и
  полноэкранный плеер, уведомление, сохранение позиции, LRU-кэш потоков 512 МБ.
- **Telegram**: вход по user-аккаунту (api_id/api_hash/телефон/код/2FA),
  выбор каналов, синхронизация, выход с удалением сессии; сессия в
  `filesDir/tg/session.db`; периодический синк через WorkManager (только Wi-Fi
  и не при низком заряде).
- **yt-dlp**: поиск (YouTube/YT Music/SoundCloud/VK), стрим, скачивание,
  импорт по ссылке/плейлисту, импорт CSV (Spotify/Я.Музыка/ВК/SC/YTM) с
  матчингом, автообновление zipapp в `filesDir/pylib` (без переустановки APK).
- **ИИ**: провайдеры `tooken|openai|openrouter|ollama|custom`, ключ только в
  EncryptedSharedPreferences, проверка соединения, категоризация батчами по 30,
  поиск по описанию (локальные кандидаты + yt-dlp).
- **Рекомендации**: локальные полки и онлайн-кандидаты через yt-dlp search,
  скоринг, кэш 3–24 ч (по умолчанию 6 ч), офлайн-фолбэк с пометкой.
- **Приватность**: без телеметрии/рекламы, подписанные URL не логируются,
  `allowBackup="false"`, в APK нет ключей, сессий и музыки.

Сборка (JDK 17, Android SDK platform 34, build-tools 34.0.0):

```bash
cd android
echo "sdk.dir=/path/to/android-sdk" > local.properties
./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug
./gradlew :app:assembleRelease   # R8, arm64-v8a, подпись из env/секретов CI
```

APK релиза: `minispot-android-1.0.0.apk` (~27 МБ). Подробности — установка,
настройка Telegram/ИИ, разрешения, батарея, FAQ, дисклеймер, удаление данных,
чек-лист проверки на устройстве — в [android/README.md](android/README.md).

## Структура репозитория

```
crates/core        общие типы и логика (thiserror, reqwest+rustls, toml)
crates/importers   yt-dlp, Spotify, загрузка в библиотеку (lofty, sha2)
crates/sync        синхронизатор Telegram (anyhow, tokio, tracing, grammers)
crates/player      плеер (egui/eframe, rodio, symphonia, souvlaki)
android/           Android-приложение (Kotlin/Compose/Media3/Chaquopy)
assets/            иконка окна и обложка по умолчанию
scripts/           ci.sh, check-release.sh, install.sh, build-linux-release.sh,
                   package-windows.ps1, minispot.iss
docs/              см. README.en.md, FAQ.md, PRIVACY.md, DISCLAIMER.md, CHANGELOG.md
config.example.toml
```

## Сборка

Требуется Rust 1.78+ (edition 2021). На Linux нужны системные библиотеки:

- `pkg-config`, `libasound2-dev` (ALSA) — звук;
- `libxkbcommon-dev`, `libx11-dev`, `libxcb1-dev`, `libxrandr-dev`,
  `libxi-dev`, `libxcursor-dev`, `libgl1-mesa-dev`, `libdbus-1-dev` — окно/OpenGL.

```bash
cargo build --release
# бинарники: target/release/player и target/release/sync
```

Быстрая установка для текущего пользователя:

```bash
./scripts/install.sh            # ~/.local/bin/minispot-player, minispot-sync, .desktop
./scripts/install.sh --prefix /usr/local
```

## Запуск

```bash
./target/release/player --config config.toml --library ./library
./target/release/sync --config config.toml --once
./target/release/sync --config config.toml --daemon
```

Опции `player`: `--config FILE`, `--library DIR` (или `MINISPOT_LIBRARY`),
`--data-dir DIR` (или `MINISPOT_DATA_DIR`), `--help`.

Опции `sync`: `--config FILE`, `--login`, `--check` (проверить сессию без
синхронизации), `--channel @name`, `--library DIR`, `--limit N`,
`--import-telethon-session FILE`, подкоманда `import`.

### config.toml

Скопируйте `config.example.toml` в `config.toml` в папку данных пользователя
(Linux: `~/.config/minispot/`, Windows: `%APPDATA%\minispot\`) или рядом с
бинарником. Все секции опциональны.

```toml
library_dir = "library"

[telegram]
api_id = 0
api_hash = "PUT_YOUR_API_HASH"
channel = "https://t.me/example_channel"
channels = []
interval_sec = 900

[import]
quality = "best"           # best | 128 | 192 | 320
cache_limit_mb = 2048
# yt_dlp = "yt-dlp"
# ffmpeg = "ffmpeg"

[ai]
provider = "tooken"        # tooken | openai | openrouter | ollama | custom
base_url = ""              # пусто = значение провайдера
model = ""                 # пусто = значение провайдера
api_key_env = "MINISPOT_AI_KEY"
temperature = 0.2
batch_size = 30
timeout_sec = 60

[recommendations]
enabled = true
external_enabled = true
refresh_hours = 6
```

**Никогда не коммитьте `config.toml`, файлы сессий, `library/` и логи.**
`config.example.toml` содержит только плейсхолдеры.

### Формат библиотеки

```
library/
├── index.json
├── audio/<id>.<ext>
├── covers/<id>.<ext>
└── cache/
    ├── recs.json
    └── streams/<id>.<ext>
```

`index.json` — массив треков; `path`/`cover_path` относительны папки библиотеки.
У импортированных треков есть `source`, `source_url`, `content_hash`,
`cached_path`, `stream_headers`.

## Перенос библиотеки

```bash
sync --config config.toml import --manifest import_manifest.json
sync --config config.toml import --csv playlist.csv --playlist "Мой плейлист"
sync --config config.toml import --url "https://music.youtube.com/playlist?list=..."
```

То же доступно на экране «Импорт библиотеки».

## ИИ-провайдеры

| Провайдер | base_url по умолчанию | Модель по умолчанию |
|-----------|-----------------------|---------------------|
| `tooken` | `https://tooken.club/v1` | `deepseek-v4.1-flash-1214` |
| `openai` | `https://api.openai.com/v1` | `gpt-4o-mini` |
| `openrouter` | `https://openrouter.ai/api/v1` | `openai/gpt-4o-mini` |
| `ollama` | `http://localhost:11434/v1` | `llama3.2` |
| `custom` | задаётся вручную | задаётся вручную |

`base_url` должен использовать HTTPS; HTTP разрешён только для localhost
(например, Ollama). Ключ можно задать через `api_key_env` (приоритет) или
`api_key` в локальном `config.toml`. Дополнительные профили ключей — `[[ai.keys]]`.

## Релиз и приватность

```bash
./scripts/ci.sh                     # fmt + clippy -D warnings + test
./scripts/check-release.sh          # репозиторий и артефакты без секретов/музыки
./scripts/build-linux-release.sh    # dist/: tar.gz и .deb
```

- Релизные артефакты не содержат `library/`, `cache/`, `session*`, `config.toml`,
  `user_data.json`, логов, музыки и `yt-dlp`.
- Windows: `scripts/package-windows.ps1` собирает zip и (при наличии Inno Setup)
  установщик `.exe` с ярлыками; см. `scripts/minispot.iss`.
- GitHub Actions: `ci.yml` (fmt/clippy/test на Linux и Windows), `release.yml`
  (сборка артефактов по тегу `v*`) и `android.yml` (unit-тесты, lint и release
  APK; подпись — из секретов `ANDROID_KEYSTORE_BASE64`,
  `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`).
- APK проверяется `scripts/check-release.sh` и CI: размер ≤ 80 МБ, внутри нет
  `config.toml`, `user_data.json`, `session.db`, `library/` и аудиофайлов.
- Подробности: [PRIVACY.md](PRIVACY.md), [DISCLAIMER.md](DISCLAIMER.md),
  [FAQ.md](FAQ.md), [AUDIT.md](AUDIT.md).

## Качество и ограничения

- `#![forbid(unsafe_code)]` во всех крейтах; в рантайме нет `unwrap()`/`expect()`.
- Покрыты тестами: `index.json`, `user_data.json`, очередь, плейлисты, поиск,
  декодер/seek, движок, MPRIS, конфиг (включая миграцию и маскирование),
  категории, ИИ-ответы и ошибки, рекомендации, yt-dlp/Spotify, пересборка
  индекса, потоковый кэш.
- **Трей не реализован** (используются MPRIS/SMTC и горячие клавиши).
- Встроенный декодер: mp3, flac, ogg/vorbis, wav, mp4 (AAC/ALAC), webm/opus, mkv.
- Без `ffmpeg` yt-dlp сохраняет лучший поток (m4a/webm/opus); mp3 128/192/320 —
  только при наличии `ffmpeg`.
- Spotify не отдаёт аудио: треки сопоставляются на YouTube и помечаются как match.
- Android: `./gradlew :app:testDebugUnitTest :app:lintDebug` зелёные, debug и
  release APK собираются (27–47 МБ); проверка на реальном устройстве/эмуляторе
  в среде сборки недоступна — сценарии устройства перечислены в
  `android/README.md`.
- Проверка на чистых Windows/Ubuntu/Debian VM и публикация GitHub-релиза требуют
  соответствующих окружений; в CI подготовлены автоматические сборки.

## Лицензия

MIT (см. `LICENSE`). Дисклеймер — в [DISCLAIMER.md](DISCLAIMER.md).
