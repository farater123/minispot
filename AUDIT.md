# Аудит minispot 0.1.0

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

- `dist/minispot-0.1.0-linux-x86_64.tar.gz` — `minispot-player`,
  `minispot-sync`, `install.sh`, `assets/icon.png`, документация,
  `config.example.toml`; без `library/`, `cache/`, `config.toml`, сессий, логов,
  музыки и `yt-dlp`;
- `dist/minispot_0.1.0_amd64.deb` — `/usr/bin/minispot-player`,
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

## 6. Известные ограничения

- Трей не реализован (MPRIS/SMTC и горячие клавиши).
- Без `ffmpeg` нет конвертации в mp3 128/192/320 (сохраняется лучший поток).
- Spotify не отдаёт аудио — используется YouTube-match.
- Внешняя полка рекомендаций и ИИ-функции зависят от доступности сети и
  выбранного провайдера.
- Проверка подлинности загружаемого `yt-dlp` ограничена HTTPS GitHub и размером
  файла; контрольная сумма не проверяется (GitHub не публикует стабильную
  сумму для `latest/download`).
