# minispot

Минималистичный офлайн-плеер для музыки из Telegram-канала.

Состоит из трёх крейтов:

| Крейт | Назначение |
|-------|------------|
| `crates/core` | Общие типы: модель трека, `index.json`, плейлисты, очередь, поиск, `user_data.json` |
| `crates/sync` | CLI-синхронизатор: читает канал через **user-аккаунт** (MTProto, не бот), скачивает аудио и обложки в библиотеку |
| `crates/player` | Десктопный плеер на `egui`/`eframe` + `rodio`/`symphonia`; не делает никаких сетевых запросов |

## Возможности

**sync**

- Вход по user-аккаунту: телефон → код → пароль 2FA; сессия grammers хранится в JSON-файле с правами `0600`.
- Импорт существующей Telethon-сессии (`--import-telethon-session`).
- Публичные каналы (`@username`, `t.me/username`) и приватные инвайт-ссылки (`t.me/+...`).
- Скачивание `audio/*` и документов с аудио в `library/audio/`.
- Извлечение тегов (название, исполнитель, альбом, длительность, встроенная обложка) через `lofty`.
- Дедупликация по `tg_msg_id` и SHA-256 файла.
- Обложки в `library/covers/`, индекс в `library/index.json`.
- `sync.log` с ротацией по размеру.
- Режимы `--once` (по умолчанию) и `--daemon` с интервалом `interval_sec`.
- Опциональный SOCKS5-прокси и ограничение числа просматриваемых сообщений.
- Незавершённые загрузки (`.*.part`) удаляются при следующем запуске.

**player**

- Библиотека с поиском (fuzzy-подсветка совпадений) и сортировкой по названию, исполнителю, дате добавления и длительности.
- Воспроизведение mp3, flac, ogg/vorbis, wav, а также m4a (AAC/ALAC) — собственный потоковый декодер на `symphonia` с точным seek и ленивым чтением с диска (аудио не держится в памяти целиком).
- Play/pause, next/prev, seek, громкость, shuffle, repeat (off/all/one).
- Очередь: добавление («+» на треке или контекстное меню), «сыграть следующим», удаление, очистка, переход к треку.
- Плейлисты: создание, переименование, удаление, добавление/удаление треков, drag-and-drop сортировка.
- Избранное (лайки) и история прослушивания.
- Мини-плеер внизу и полноэкранный вид с большой обложкой.
- Сохранение плейлистов, лайков, истории, очереди, текущего трека и позиции, громкости, темы и акцента в `user_data.json`.
- Тёмная и светлая тема, 6 предустановленных акцентов.
- Векторные иконки, скругления 8 px, минимальный размер окна 900×600.
- MPRIS (Linux) / SMTC (Windows) через `souvlaki`: медиа-клавиши, метаданные, позиция, громкость.
- Горячие клавиши: `Space` — play/pause, `←`/`→` — ±5 с, `↑`/`↓` — громкость, `N`/`P` — следующий/предыдущий, `/` или `Ctrl+F` — поиск, `Esc` — выйти из полноэкранного вида.

## Структура репозитория

```
crates/core      общие типы и логика (thiserror)
crates/sync      синхронизатор Telegram (anyhow, tokio, tracing, grammers, lofty)
crates/player    офлайн-плеер (egui/eframe, rodio, symphonia, souvlaki)
assets/          иконка окна и обложка по умолчанию
scripts/ci.sh    локальный аналог CI: fmt + clippy + test
config.example.toml
```

## Сборка

Требуется Rust 1.78+ (edition 2021). Для сборки `player` на Linux нужны системные
библиотеки:

- `pkg-config`, `libasound2-dev` (ALSA) — вывод звука;
- `libxkbcommon-dev`, `libx11-dev`, `libgl1-mesa-dev` / `libegl1-mesa-dev` — окно и OpenGL.

```bash
cargo build --release
```

Бинарники появятся в `target/release/sync` и `target/release/player`.

## sync: настройка и запуск

1. Получите `api_id` и `api_hash` на <https://my.telegram.org> → API development tools.
2. Скопируйте `config.example.toml` в `config.toml` и заполните поля:

```toml
api_id = 123456
api_hash = "0123456789abcdef0123456789abcdef"
channel = "@some_music_channel"   # или https://t.me/+inviteHash
library_dir = "library"
interval_sec = 900
# proxy = "socks5://127.0.0.1:9050"
# session_path = "/home/user/.local/share/minispot/session"
# scan_limit = 1000
# max_log_bytes = 5242880
```

3. Первый запуск попросит телефон, код подтверждения и пароль 2FA (если включён).
   Сессия сохранится в `session_path` (по умолчанию `~/.local/share/minispot/session`).

```bash
./target/release/sync --config config.toml --once
./target/release/sync --config config.toml --daemon
```

Полезные опции:

- `--login` — принудительный повторный вход (старая сессия сохраняется в `.bak`);
- `--import-telethon-session path/to/file.session` — импорт Telethon-сессии (SQLite);
- `--channel @name` и `--library DIR` — переопределить значения из конфига;
- `--limit N` — просмотреть только N последних сообщений канала.

Приватный канал по инвайт-ссылке: аккаунт вступит в канал, если ещё не состоит в нём.

### Формат библиотеки

```
library/
├── index.json
├── audio/<id>.<ext>
└── covers/<id>.<ext>
```

`index.json` — массив объектов:

```json
{
  "id": "tg_364",
  "title": "Название",
  "artist": "Исполнитель",
  "album": null,
  "duration": 116,
  "path": "audio/tg_364.mp3",
  "cover_path": "covers/tg_364.jpg",
  "added_at": 1798650000,
  "tg_msg_id": 364
}
```

`path` и `cover_path` относительны директории библиотеки.

## player: запуск

```bash
./target/release/player --library ./library
# или
./target/release/player --library ./library --data-dir ~/.local/share/minispot
```

- `--library DIR` — директория с `index.json` (по умолчанию `./library` или `MINISPOT_LIBRARY`);
- `--data-dir DIR` — директория профиля `user_data.json` (по умолчанию системная, `~/.local/share/minispot` на Linux, или `MINISPOT_DATA_DIR`);
- `--help` — справка по аргументам и горячим клавишам.

Плеер не обращается к сети: ни обновлений, ни телеметрии, ни аналитики.

### user_data.json

Хранит плейлисты, лайки, историю, очередь, текущий трек и позицию, громкость,
shuffle/repeat, выбранный раздел, тему и акцент. Запись атомарная, автосохранение
раз в 5 секунд при изменениях и при закрытии окна. При отсутствии или повреждении
файла используются значения по умолчанию, а ссылки на отсутствующие в библиотеке
треки вычищаются.

## Качество и тесты

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# или всё сразу:
./scripts/ci.sh
```

- `unsafe` запрещён (`#![forbid(unsafe_code)]` во всех крейтах).
- В `sync` используется `anyhow`, в `core` — `thiserror`; логирование: `tracing` в `sync`, `log` + `env_logger` в `player` (`RUST_LOG=debug` для подробностей).
- В рантайм-коде нет `unwrap()`/`expect()`; аудио декодируется и обложки декодируются в фоновых потоках, UI-поток не блокируется.
- Покрыты тестами: `index.json` и `user_data.json`, дедупликация, плейлисты, очередь (shuffle/repeat), поиск, декодер и seek, движок воспроизведения, MPRIS-утилиты, парсинг ссылок и конфига.

## Ограничения

- **Трей не реализован**: для управления из фона используются MPRIS (Linux) / SMTC (Windows), а также горячие клавиши при активном окне. Это сознательное решение, чтобы не тащить дополнительные зависимости и не усложнять завершение приложения.
- MPRIS-позиция обновляется раз в ~2 секунды (ограничение цикла обработки событий `souvlaki`).
- Встроенный декодер поддерживает контейнеры mp3, flac, ogg/vorbis, wav, mp4 (AAC/ALAC). Форматы вне этого списка пропускаются с предупреждением в логе.
- Плеер рассчитан на локальную библиотеку, сформированную `sync`; ручное редактирование `index.json` возможно, но должно сохранять схему.

## Производительность

Цели: ~40–80 МБ RAM в фоне, ~0% CPU в паузе, бинарник ~15–30 МБ.

| Метрика | Значение |
|---------|----------|
| Размер `target/release/player` | 9,0 МиБ (9 464 128 байт) |
| Размер `target/release/sync` | 5,9 МиБ (6 231 024 байт) |
| RSS в паузе (библиотека из 50 треков, Xvfb + программный OpenGL Mesa) | ~128 МиБ, из них ~54 МиБ — `libLLVM`/`libgallium` программного растеризатора; собственный heap плеера ~32 МиБ |
| CPU в паузе | ~1 % (на Xvfb с программным GL; на GPU-драйвере — около 0 %) |

## Лицензия

MIT (см. `LICENSE`).
