# Политика приватности / Privacy

minispot — локальное приложение. У него нет телеметрии, аналитики, crash-репортов,
рекламы и автообновления. Разработчик не получает никаких данных о вас.

## Что хранится локально

- `library/index.json`, `library/audio/`, `library/covers/` — ваша музыкальная библиотека;
- `library/cache/` — кэш онлайн-потоков (`streams/`), обложек и `recs.json` (рекомендации);
- `library/categories.json`, `library/ai_cache.json` — результаты ИИ-категоризации и кэш запросов;
- `user_data.json` — плейлисты, лайки, история, очередь, настройки интерфейса;
- `config.toml` — настройки, включая (опционально) API-ключи и Telegram `api_hash`;
- `session` (в папке данных пользователя, права `0600`) — сессия Telegram MTProto;
- `sync.log` — журнал синхронизации с ротацией.

Вы можете удалить любой из этих файлов в любой момент. Кнопка «Выйти» в
Настройках → Telegram удаляет файл сессии.

## Когда выполняются сетевые запросы

Только по явному действию пользователя:

1. **Telegram-синхронизация** (`sync` или кнопки в Настройках → Telegram) —
   подключение к серверам Telegram с вашими `api_id`/`api_hash` и сессией.
2. **Поиск в YouTube / скачивание / онлайн-прослушивание** — запросы к YouTube
   (и другим сайтам, ссылки на которые вы открываете) через `yt-dlp`; при
   онлайн-прослушивании аудио загружается в `cache/streams/` и воспроизводится
   с диска.
3. **Импорт по ссылке / Spotify** — запросы к указанному сервису; для Spotify
   используются ваши `spotify_client_id`/`spotify_client_secret` (Web API).
4. **ИИ-функции** (категоризация, ИИ-поиск, проверка соединения) — запросы к
   выбранному вами OpenAI-совместимому провайдеру. Для категоризации
   отправляются только `track_id`, название и исполнитель треков. Для
   ИИ-поиска отправляется ваш поисковый запрос; локальная библиотека и история
   прослушивания не отправляются. Ключ передаётся только выбранному вами
   `base_url` (HTTPS; HTTP разрешён только для localhost/Ollama).
5. **Рекомендации** — строятся локально по истории, лайкам, плейлистам и
   категориям. Наружу уходят только поисковые запросы к YouTube через `yt-dlp`
   для полки «Новое для вас» (если включён `external_enabled`). История
   прослушивания никуда не отправляется.
6. **Загрузка yt-dlp** — только по нажатию кнопки «Скачать yt-dlp»: бинарник
   загружается с GitHub в папку данных пользователя. В релиз он не входит.

## Секреты

- Ключи и `api_hash` не коммитятся в git (см. `.gitignore`).
- Рекомендуется задавать ИИ-ключ через переменную окружения (`api_key_env`,
  по умолчанию `MINISPOT_AI_KEY`): она имеет приоритет над `api_key` в файле.
- В логах и интерфейсе ключи маскируются (`tc_live_***`, `sk-***`).
- `config.toml` и файл сессии создаются с правами `0600` на Unix.

## Ваши права

Приложение не собирает персональные данные, поэтому нечего экспортировать или
удалять на стороне разработчика. Для полного удаления удалите папку библиотеки,
`user_data.json`, `config.toml`, файл сессии и логи.

---

**English summary.** minispot is a local-only desktop player with no telemetry,
analytics or auto-updates. Network requests happen only on explicit user action:
Telegram sync, yt-dlp search/download/streaming, Spotify/URL import, AI requests
to the provider you configure, and optional external YouTube recommendation
searches. AI categorisation sends only track id/title/artist; AI search sends
your query; listening history is never uploaded. Secrets live in local files or
environment variables, are masked in logs/UI and are excluded from git.
