"""yt-dlp bridge: search, stream URL resolution, download and self-update.

All heavy network work runs on Chaquopy worker threads (never the UI thread).
Signed media URLs are returned to Kotlin but never logged."""
import json
import os
import re
import sys
import time

from . import metadata

_UPDATE_NAME = "yt_dlp.zip"
_state = {"pylib_dir": ""}


def configure(pylib_dir):
    _state["pylib_dir"] = pylib_dir or ""
    update = _update_path()
    if update and os.path.exists(update) and update not in sys.path:
        sys.path.insert(0, update)


def _update_path():
    base = _state.get("pylib_dir") or ""
    return os.path.join(base, _UPDATE_NAME) if base else ""


def _ytdlp():
    update = _update_path()
    if update and os.path.exists(update):
        if update not in sys.path:
            sys.path.insert(0, update)
    import yt_dlp
    return yt_dlp


def _err(exc):
    text = str(exc)
    lowered = text.lower()
    if "unsupported url" in lowered or "is not a valid url" in lowered:
        return "Неподдерживаемая ссылка"
    if "sign in" in lowered or "login" in lowered or "private" in lowered:
        return "Видео недоступно или требует авторизации"
    if "unavailable" in lowered or "not available" in lowered:
        return "Видео недоступно"
    if "timed out" in lowered or "timeout" in lowered:
        return "Превышено время ожидания сети"
    if "getaddrinfo" in lowered or "name resolution" in lowered or "network" in lowered:
        return "Нет соединения с интернетом"
    if "requested format" in lowered:
        return "Не удалось подобрать аудиопоток"
    # Never surface signed media URLs (or any URL) in errors shown to the UI.
    text = re.sub(r"https?://\S+", "[url]", text)
    return "Ошибка yt-dlp: " + text[:180]


def _clean(text):
    if not text:
        return ""
    return str(text).strip()


def _result_from_entry(entry):
    url = entry.get("webpage_url") or entry.get("url") or ""
    if entry.get("id") and not url.startswith("http"):
        url = "https://www.youtube.com/watch?v=" + str(entry["id"])
    artist = _clean(entry.get("artist") or entry.get("uploader") or entry.get("channel"))
    return {
        "title": _clean(entry.get("title")) or "Без названия",
        "artist": artist or "Неизвестный исполнитель",
        "url": url,
        "duration": int(entry.get("duration") or 0),
        "thumbnail": entry.get("thumbnail"),
        "id": _clean(entry.get("id")),
        "view_count": int(entry.get("view_count") or 0),
        "source": "youtube",
    }


def search(query, limit=10):
    try:
        yt_dlp = _ytdlp()
        opts = {"quiet": True, "no_warnings": True, "skip_download": True, "extract_flat": "in_playlist", "noplaylist": True, "socket_timeout": 20}
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(f"ytsearch{int(limit)}:{query}", download=False)
        entries = info.get("entries") or []
        results = [_result_from_entry(e) for e in entries if e]
        return {"ok": True, "results": results}
    except Exception as exc:
        return {"ok": False, "error": _err(exc)}


def stream_url(url):
    try:
        yt_dlp = _ytdlp()
        opts = {"quiet": True, "no_warnings": True, "skip_download": True, "noplaylist": True, "format": "bestaudio[ext=m4a]/bestaudio/best", "socket_timeout": 25}
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=False)
        if info.get("entries"):
            info = next((e for e in info["entries"] if e), info)
        direct = info.get("url")
        if not direct:
            formats = info.get("formats") or []
            audio = [f for f in formats if f.get("url") and (f.get("acodec") or "") != "none"]
            if not audio:
                return {"ok": False, "error": "Не удалось получить аудиопоток"}
            direct = audio[-1]["url"]
        headers = info.get("http_headers") or {}
        return {
            "ok": True,
            "stream": {
                "url": direct,
                "headers": {str(k): str(v) for k, v in headers.items()},
                "title": _clean(info.get("title")) or "Онлайн-трек",
                "artist": _clean(info.get("artist") or info.get("uploader") or info.get("channel")) or "Интернет",
                "duration": int(info.get("duration") or 0),
                "thumbnail": info.get("thumbnail"),
            },
        }
    except Exception as exc:
        return {"ok": False, "error": _err(exc)}


def download(url, library_dir, quality="best"):
    try:
        yt_dlp = _ytdlp()
        audio_dir = os.path.join(library_dir, "audio")
        os.makedirs(audio_dir, exist_ok=True)
        fmt = {
            "best": "bestaudio[ext=m4a]/bestaudio",
            "128": "bestaudio[abr<=128]/bestaudio",
            "192": "bestaudio[abr<=192]/bestaudio",
            "320": "bestaudio[abr<=320]/bestaudio",
        }.get(quality, "bestaudio[ext=m4a]/bestaudio")
        opts = {
            "quiet": True,
            "no_warnings": True,
            "format": fmt,
            "outtmpl": os.path.join(audio_dir, "yt_%(id)s.%(ext)s"),
            "noplaylist": True,
            "socket_timeout": 30,
            "retries": 2,
        }
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=True)
            if info.get("entries"):
                info = next((e for e in info["entries"] if e), info)
            path = ydl.prepare_filename(info)
        if not os.path.exists(path):
            return {"ok": False, "error": "Файл не сохранился"}
        video_id = _clean(info.get("id")) or str(int(time.time()))
        track_id = "yt_" + video_id
        track = metadata.make_track(
            track_id,
            path,
            library_dir,
            fallback_title=_clean(info.get("title")),
            fallback_artist=_clean(info.get("artist") or info.get("uploader") or info.get("channel")),
            added_at=int(time.time()),
        )
        metadata.write_index(library_dir, [track])
        return {"ok": True, "track": track}
    except Exception as exc:
        return {"ok": False, "error": _err(exc)}


def playlist_entries(url, limit=100):
    try:
        yt_dlp = _ytdlp()
        opts = {"quiet": True, "no_warnings": True, "skip_download": True, "extract_flat": "in_playlist", "socket_timeout": 25}
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=False)
        entries = info.get("entries")
        if entries is None:
            entries = [info]
        results = [_result_from_entry(e) for e in entries if e][: int(limit)]
        return {"ok": True, "results": results, "title": _clean(info.get("title"))}
    except Exception as exc:
        return {"ok": False, "error": _err(exc)}


def match_track(title, artist, duration=0):
    """Find the best yt-dlp match for an imported metadata row."""
    query = f"{artist} {title}".strip()
    if not query:
        return {"ok": False, "error": "Пустая строка"}
    found = search(query, 5)
    if not found.get("ok"):
        return found
    best = None
    best_score = -1.0
    for item in found["results"]:
        score = _match_score(title, artist, duration, item)
        if score > best_score:
            best_score = score
            best = item
    if best is None or best_score < 0.35:
        return {"ok": True, "match": None, "score": best_score}
    return {"ok": True, "match": best, "score": best_score}


def _match_score(title, artist, duration, item):
    def norm(s):
        return "".join(ch.lower() for ch in (s or "") if ch.isalnum() or ch == " ").split()

    def overlap(a, b):
        sa, sb = set(norm(a)), set(norm(b))
        if not sa or not sb:
            return 0.0
        return len(sa & sb) / len(sa | sb)

    score = 0.65 * overlap(title, item.get("title", "")) + 0.35 * overlap(artist, item.get("artist", ""))
    if duration and item.get("duration"):
        diff = abs(int(duration) - int(item["duration"]))
        if diff <= 2:
            score += 0.15
        elif diff <= 8:
            score += 0.05
        else:
            score -= 0.1
    return score


def version():
    try:
        yt_dlp = _ytdlp()
        return {"ok": True, "version": getattr(yt_dlp.version, "__version__", "unknown")}
    except Exception as exc:
        return {"ok": False, "error": _err(exc)}


def update(pylib_dir=None):
    """Download the latest yt-dlp zipapp into filesDir/pylib and re-import it."""
    try:
        import requests
        if pylib_dir:
            configure(pylib_dir)
        update_path = _update_path()
        if not update_path:
            return {"ok": False, "error": "Не задана папка для обновлений"}
        os.makedirs(os.path.dirname(update_path), exist_ok=True)
        resp = requests.get(
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp",
            timeout=60,
            headers={"User-Agent": "minispot-android"},
        )
        resp.raise_for_status()
        data = resp.content
        if len(data) < 1024 * 1024 or not data.startswith(b"PK"):
            return {"ok": False, "error": "Некорректный файл обновления yt-dlp"}
        tmp = update_path + ".tmp"
        with open(tmp, "wb") as fh:
            fh.write(data)
        os.replace(tmp, update_path)
        for name in [n for n in sys.modules if n == "yt_dlp" or n.startswith("yt_dlp.")]:
            del sys.modules[name]
        if update_path in sys.path:
            sys.path.remove(update_path)
        sys.path.insert(0, update_path)
        yt_dlp = _ytdlp()
        return {"ok": True, "version": getattr(yt_dlp.version, "__version__", "unknown")}
    except Exception as exc:
        return {"ok": False, "error": _err(exc)}
