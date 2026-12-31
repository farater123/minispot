"""Metadata/cover helpers shared by the Telegram and yt-dlp bridges."""
import hashlib
import json
import os

try:
    from mutagen import File as MutagenFile
    from mutagen.id3 import APIC
    from mutagen.flac import Picture
    from mutagen.mp4 import MP4Cover
except Exception:  # pragma: no cover - mutagen is pinned in build.gradle.kts
    MutagenFile = None


def file_hash(path, limit=1024 * 1024):
    digest = hashlib.sha1()
    with open(path, "rb") as fh:
        while True:
            chunk = fh.read(65536)
            if not chunk:
                break
            digest.update(chunk)
            if digest.digest_size and fh.tell() > limit:
                break
    return digest.hexdigest()[:16]


def probe(path):
    """Return title/artist/album/duration for an audio file."""
    info = {"title": os.path.splitext(os.path.basename(path))[0], "artist": "", "album": None, "duration": 0}
    if MutagenFile is None:
        return info
    try:
        audio = MutagenFile(path, easy=True)
        if audio is None:
            return info
        tags = audio.tags or {}
        title = tags.get("title")
        artist = tags.get("artist")
        album = tags.get("album")
        if title:
            info["title"] = str(title[0])
        if artist:
            info["artist"] = str(artist[0])
        if album:
            info["album"] = str(album[0])
        if getattr(audio, "info", None) is not None:
            info["duration"] = int(audio.info.length or 0)
    except Exception:
        pass
    return info


def extract_cover(path, cover_path):
    """Extract embedded artwork into cover_path. Returns True when saved."""
    if MutagenFile is None:
        return False
    try:
        audio = MutagenFile(path)
        if audio is None:
            return False
        data = None
        mime = "image/jpeg"
        tags = getattr(audio, "tags", None)
        if tags is not None:
            if hasattr(tags, "getall"):
                pictures = tags.getall("APIC")
                if pictures:
                    data = pictures[0].data
                    mime = pictures[0].mime or mime
            if data is None and hasattr(tags, "get"):
                covr = tags.get("covr")
                if covr:
                    data = bytes(covr[0])
            if data is None:
                pictures = getattr(tags, "pictures", None)
                if pictures:
                    data = pictures[0].data
                    mime = pictures[0].mime or mime
        if data is None:
            return False
        ext = ".png" if "png" in mime else ".jpg"
        if not cover_path.endswith(ext):
            cover_path = os.path.splitext(cover_path)[0] + ext
        os.makedirs(os.path.dirname(cover_path), exist_ok=True)
        with open(cover_path, "wb") as fh:
            fh.write(data)
        return True
    except Exception:
        return False


def make_track(track_id, path, library_dir, fallback_title="", fallback_artist="", added_at=0, tg_msg_id=0):
    info = probe(path)
    title = info["title"] or fallback_title
    artist = info["artist"] or fallback_artist
    cover_rel = None
    cover_abs = os.path.join(library_dir, "covers", track_id)
    if extract_cover(path, cover_abs):
        for ext in (".jpg", ".png"):
            candidate = cover_abs if cover_abs.endswith(ext) else os.path.splitext(cover_abs)[0] + ext
            if os.path.exists(candidate):
                cover_rel = os.path.relpath(candidate, library_dir).replace(os.sep, "/")
                break
    rel = os.path.relpath(path, library_dir).replace(os.sep, "/")
    return {
        "id": track_id,
        "title": title,
        "artist": artist,
        "album": info["album"],
        "duration": info["duration"],
        "path": rel,
        "cover_path": cover_rel,
        "added_at": added_at,
        "tg_msg_id": tg_msg_id,
    }


def write_index(library_dir, tracks):
    """Merge tracks into index.json atomically and return the merged list."""
    index_path = os.path.join(library_dir, "index.json")
    existing = []
    if os.path.exists(index_path):
        try:
            with open(index_path, "r", encoding="utf-8") as fh:
                existing = json.load(fh)
        except Exception:
            existing = []
    by_id = {t["id"]: t for t in existing if isinstance(t, dict) and "id" in t}
    for track in tracks:
        by_id[track["id"]] = track
    merged = sorted(by_id.values(), key=lambda t: t.get("added_at", 0), reverse=True)
    os.makedirs(library_dir, exist_ok=True)
    tmp = index_path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fh:
        json.dump(merged, fh, ensure_ascii=False, indent=2)
    os.replace(tmp, index_path)
    return merged
