# Аудит minispot 1.1.0

Дата: 2026-12-31. Проверка выполнена на Linux (Rust nightly, `cargo fmt`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
`scripts/check-release.sh`, локальная сборка `.deb`/tar.gz).

## 1. Секреты и личные данные

**Git-история.** Просмотрены все коммиты (`git log --all -p`) на шаблоны
`tc_live_*`, `sk-*`, `api_key = "..."`, `api_hash = "..."`, личные пути.
Найдены только заведомые плейсхолдеры:

- `api_hash = "0123456789abcdef0123456789abcdef"` в `README.md` и тестах
  `crates/core/src/config.rs`;
- `api_key = "tc_live_REPLACE_WITH_YOUR_KEY"` / `"placeholder"` в старых
  версиях `config.example.toml` и тестах.

Реальных ключей, `api_hash`, сессий, музыки и `user_data.json` в истории нет.
Рабочий `config.toml` с ключом пользователя не отслеживается git.

**Рабочее дерево.** `scripts/check-release.sh` проверяет:

- отсутствие в `git ls-files` файлов `library/`, `cache/`, `dist/`,
  `config.toml`, `user_data.json`, `categories.json`, `ai_cache.json`,
  `recs.json`, `index.json`, `.sync_state.json`, `session*`, `*.session`,
  `*.log`, аудио и `yt-dlp`;
- отсутствие секретов в отслеживаемых файлах;
- что `config.example.toml` содержит только плейсхолдеры (нет 32-hex
  `api_hash`, нет inline `api_key`);
- что переданные артефакты не содержат приватных файлов, музыки и `yt-dlp`.

**`.gitignore`** исключает `config.toml`, `session*`, `*.session*`, `library/`,
`cache/`, `user_data.json`, `categories.json`, `ai_cache.json`, `recs.json`,
`index.json`, `.sync_state.json`, `*.log*`, `.env*`, `dist/`.

**Вывод.** Утечек секретов не обнаружено. Пользователям всё равно рекомендуется
задавать ИИ-ключ через `api_key_env` (`MINISPOT_AI_KEY`), а не в `config.toml`.

## 2. Приватность и сеть

- Телеметрии, аналитики, crash-репортов и автообновлений нет.
- Сетевые запросы только по действию пользователя: Telegram (`sync`/UI),
  `yt-dlp` (поиск/скачивание/поток/обновление/загрузка бинарника с GitHub),
  Spotify Web API (если заданы ключи), ИИ-провайдер (выбранный пользователем
  `base_url`), внешние рекомендации (`yt-dlp` search для полки «Новое для вас»,
  отключается `external_enabled`).
- ИИ-категоризация отправляет только `track_id`, название и исполнитель.
- ИИ-поиск отправляет только поисковый запрос; локальная библиотека и история
  не отправляются.
- `base_url` ИИ проверяется: HTTPS, HTTP только для localhost/Ollama.
- Ключи маскируются в UI/логах (`mask_secret`: `tc_live_***`, `sk-***`).
- Кэш рекомендаций `library/cache/recs.json` ограничен `refresh_hours` (1–24 ч).
- `config.toml` и файл сессии создаются с правами `0600` на Unix.
- Онлайн-потоки кэшируются в `library/cache/streams/` с LRU-лимитом
  `cache_limit_mb`; при загрузке нового трека старые файлы удаляются, текущий
  файл не трогается.

## 3. Безопасность кода

- `#![forbid(unsafe_code)]` в `core`, `importers`, `player`, `sync`.
- В рантайм-коде нет `unwrap()`/`expect()` (проверено сканированием файлов до
  `#[cfg(test)]`; оставшиеся вхождения — только в тестах).
- Внешние команды: `yt-dlp` запускается с массивом аргументов (без shell),
  входные данные передаются после `--`; число одновременных процессов
  ограничено (2), есть таймауты и понятные ошибки.
- Загрузка `yt-dlp` идёт только по кнопке с HTTPS GitHub, с проверкой размера
  (≥ 512 КиБ) и атомарной заменой файла; на Unix выставляется `0755`.
- Файлы конфигурации/индексов пишутся атомарно (tmp + rename).
- `sync` не выполняет shell-команд; 2FA-пароль читается из stdin.

## 4. Релизные артефакты

Локально собраны и проверены:

- `dist/minispot-1.1.0-linux-x86_64.tar.gz` — `minispot-player`,
  `minispot-sync`, `install.sh`, `assets/icon.png`, документация,
  `config.example.toml`; без `library/`, `cache/`, `config.toml`, сессий, логов,
  музыки и `yt-dlp`;
- `dist/minispot_1.1.0_amd64.deb` — `/usr/bin/minispot-player`,
  `/usr/bin/minispot-sync`, `.desktop`, иконка, документация; зависимости
  `libasound2 | libasound2t64`, `libgl1`, `libx11-6`, `libxkbcommon0`,
  `libdbus-1-3` и др.;
- `scripts/check-release.sh` на репозитории и staged-каталоге — `OK`.

`install.sh` проверен на распакованном tar.gz во временный `--prefix`.

## 5. Что не проверено в этой среде

- Сборка и запуск на чистой Windows 10/11: подготовлены
  `scripts/package-windows.ps1` и `scripts/minispot.iss` (zip + Inno Setup,
  ярлыки в меню «Пуск» и на рабочем столе), но Windows/Inno Setup здесь
  недоступны.
- Установка `.deb` на чистых Ubuntu 22.04/24.04 и Debian 12: пакет собран через
  `dpkg-deb`, но чистые VM недоступны.
- Публикация GitHub-релиза по тегу `v*`: workflow `.github/workflows/release.yml`
  готов, но требует удалённого репозитория и тега.
- Подпись бинарников (code signing) не настроена.
- Проверка работы `yt-dlp -U` на read-only установке из пакета: при ошибке
  показывается сообщение; кнопка «Скачать yt-dlp» сохраняет бинарник в папку
  данных пользователя.

## 6. Профилирование (19.4)

Замеры на Linux, Xvfb `:99` (программный OpenGL/llvmpipe), release-сборка,
синтетическая библиотека на 10 000 треков (`index.json` 1,8 МБ) и реальная
библиотека на 180 треков. Скрипт замера: запуск `player --config ... --library
... --data-dir ...`, ожидание окна `minispot` через `xwininfo`, затем 2 с
прогрева, замер `VmRSS` и `utime+stime` за 5 с в паузе.

| Метрика | До (0.1.0, 10k) | После (1.1.0, 10k) | После (1.1.0, 180) |
|---------|------------------|---------------------|---------------------|
| Старт до окна | 434 мс | 214 мс | 74 мс |
| RSS сразу после старта | 117,8 МБ | 131,4 МБ | 126,0 МБ |
| RSS в паузе | 148,7 МБ | 131,4 МБ | 126,0 МБ |
| CPU в паузе (5 с) | 96,2 % | 0,8 % | 1,0 % |

- CPU в паузе упал с ~96 % (каждый кадр перестраивались и перерисовывались
  все 10 000 строк) до <1 % (погрешность замера на Xvfb); repaint-политика —
  10 fps при игре, 80 мс при фоновых задачах, по требованию в паузе.
- RSS в Xvfb в основном состоит из разделяемых библиотек Mesa/llvmpipe
  (`RssFile` ≈ 78 МБ) и анонимной памяти ≈ 46 МБ (egui, шрифты, кэш обложек,
  индекс). Цель <80 МБ RSS в фоне на реальном GPU не подтверждена в этой
  среде; анонимная память укладывается в 46 МБ.
- `cargo test -p minispot-player handles_ten_thousand_tracks_quickly`: 4 полных
  сортировки + фильтра 10 000 треков в debug-сборке — 727 мс (в release
  значительно быстрее); тест ограничен 5 с и выполняется в CI.

Что изменено:

- виртуализация списков: `ScrollArea::show_rows` с фиксированной высотой
  строки 60 px и ленивым созданием `Row` только для видимых строк
  (библиотека/избранное/история/плейлисты);
- кэш `view_ids` (`ViewKey`: view + применённый поиск + сортировка + ревизия),
  инвалидация при действиях пользователя, импорте, перезагрузке индекса и
  пересборке `index.json`; сортировка через `sort_by_cached_key`;
- LRU-кэш миниатюр обложек (`MAX_THUMBS = 160`, `access`/`tick`, eviction;
  большие обложки управляются `keep_only_big`); тест
  `thumbnail_cache_evicts_least_recently_used`;
- дебаунс поиска 180 мс: фильтрация и сортировка применяются после паузы в
  вводе, а не на каждое нажатие клавиши;
- release-профиль: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`,
  `strip = true`, `panic = "abort"`.

## 7. Известные ограничения

- Трей не реализован (MPRIS/SMTC и горячие клавиши).
- Без `ffmpeg` нет конвертации в mp3 128/192/320 (сохраняется лучший поток).
- Spotify не отдаёт аудио — используется YouTube-match.
- Внешняя полка рекомендаций и ИИ-функции зависят от доступности сети и
  выбранного провайдера.
- Проверка подлинности загружаемого `yt-dlp` ограничена HTTPS GitHub и размером
  файла; контрольная сумма не проверяется (GitHub не публикует стабильную
  сумму для `latest/download`).

## Android 1.0.0

Дата: 2026-12-31. Сборка и проверка: JDK 17 (`/home/w/.local/jdk/jdk-17.0.21.1+2`),
Android SDK platform 34 / build-tools 34.0.0, Gradle 8.9.

- `./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug
  :app:assembleRelease` — `BUILD SUCCESSFUL`; lint: 0 ошибок (26 исправленных
  `UnsafeOptInUsageError` Media3, 73 предупреждения).
- JVM unit-тесты (7): fuzzy-поиск и сортировка, локальные полки рекомендаций,
  фильтрация/ранжирование внешних кандидатов, ограничение запросов (3–5),
  CSV Spotify и строк «Artist - Title», провайдеры ИИ и маскирование ключей.
- Release APK `minispot-android-1.0.0.apk`: 27 МБ (лимит 80 МБ), R8 +
  shrinkResources, arm64-v8a; debug APK 47 МБ. `apksigner verify`: v2/v3 OK
  (локальный keystore вне репозитория; в CI — секреты GitHub).
- В APK нет `config.toml`, `user_data.json`, `session.db`, `library/`, аудио и
  ключей; Python-модули (Telethon, yt-dlp, mutagen, requests) зафиксированы по
  версиям в `android/app/build.gradle.kts`.
- Приватность: `allowBackup="false"`, backup-правила исключают данные,
  API-ключ и `api_hash` — в EncryptedSharedPreferences (Android Keystore),
  подписанные URL потоков не логируются, телеметрии/рекламы нет.
- По скриншоту с устройства (2027-01-02) выявлена и исправлена ошибка
  `Cannot use GenericPlatform on Android`: приложение переведено на
  `PyApplication` + явный `Python.start(AndroidPlatform(this))` перед
  `PythonBridge.configure`; вкладка рекомендаций сокращена до «Подборки».
  После исправления APK пересобран, подписан и заменён в релизе
  `android-v1.0.0`.
- Ограничение среды: нет Android-эмулятора/устройства, поэтому UI, реальный
  вход в Telegram (требует интерактивного кода) и воспроизведение на устройстве
  не проверялись; чек-лист ручной проверки — в `android/README.md`.
