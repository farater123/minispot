"""Telethon bridge: interactive login and channel audio sync.

Only the phone/code/password are passed transiently; they are never logged or
stored on disk. The Telethon SQLite session lives in the app sandbox
(filesDir/tg/session.db)."""
import asyncio
import json
import os
import time

from . import metadata

_pending = {"client": None, "loop": None, "phone": None, "api_id": 0, "api_hash": "", "session_dir": ""}


def _session_path(session_dir):
    os.makedirs(session_dir, exist_ok=True)
    return os.path.join(session_dir, "session.db")


def _new_session(path):
    """Open Telethon's SQLiteSession with the exact filename (no .session suffix)."""
    from telethon.sessions import SQLiteSession
    from telethon.sessions import sqlite as sqlite_session_module
    original = sqlite_session_module.EXTENSION
    try:
        sqlite_session_module.EXTENSION = os.path.splitext(path)[1] or original
        return SQLiteSession(path)
    finally:
        sqlite_session_module.EXTENSION = original


def _ensure_loop():
    if _pending["loop"] is None:
        loop = asyncio.new_event_loop()
        _pending["loop"] = loop
        asyncio.set_event_loop(loop)
    return _pending["loop"]


def _run(coro):
    loop = _ensure_loop()
    return loop.run_until_complete(coro)


def _error(exc):
    text = str(exc)
    if "AUTH_KEY" in text or "auth key" in text.lower():
        return {"ok": False, "error": "Сессия недействительна — выйдите из аккаунта и войдите заново"}
    if "PHONE_CODE" in text:
        return {"ok": False, "error": "Неверный код подтверждения"}
    if "PASSWORD" in text:
        return {"ok": False, "error": "Неверный пароль 2FA"}
    if "FLOOD" in text:
        return {"ok": False, "error": "Слишком много попыток, подождите немного"}
    if "ApiId" in text or "api_id" in text:
        return {"ok": False, "error": "Проверьте api_id и api_hash"}
    if "Connection" in text or "Connect" in text or "Timeout" in text:
        return {"ok": False, "error": "Нет соединения с Telegram"}
    return {"ok": False, "error": "Ошибка Telegram: " + text[:180]}


def _import_telethon():
    from telethon import TelegramClient
    from telethon.errors import SessionPasswordNeededError
    return TelegramClient, SessionPasswordNeededError


async def _connect(api_id, api_hash, phone, session_dir):
    TelegramClient, _ = _import_telethon()
    existing = _pending.get("client")
    if (
        existing is not None
        and _pending.get("api_id") == int(api_id)
        and _pending.get("api_hash") == api_hash
        and getattr(existing, "is_connected", lambda: False)()
    ):
        return existing
    client = TelegramClient(_new_session(_session_path(session_dir)), int(api_id), api_hash)
    await client.connect()
    _pending.update({"client": client, "phone": phone, "api_id": int(api_id), "api_hash": api_hash, "session_dir": session_dir})
    return client


def send_code(api_id, api_hash, phone, session_dir):
    try:
        async def go():
            client = await _connect(api_id, api_hash, phone, session_dir)
            if await client.is_user_authorized():
                return {"ok": True, "authorized": True}
            sent = await client.send_code_request(phone)
            return {"ok": True, "authorized": False, "phone_code_hash": sent.phone_code_hash}
        return _run(go())
    except Exception as exc:
        return _error(exc)


def sign_in(api_id, api_hash, phone, code, phone_code_hash, password, session_dir):
    try:
        async def go():
            TelegramClient, SessionPasswordNeededError = _import_telethon()
            client = _pending.get("client")
            if client is None:
                client = await _connect(api_id, api_hash, phone, session_dir)
            if await client.is_user_authorized():
                return {"ok": True, "authorized": True}
            try:
                await client.sign_in(phone=phone, code=code, phone_code_hash=phone_code_hash)
                return {"ok": True, "authorized": True}
            except SessionPasswordNeededError:
                if not password:
                    return {"ok": False, "need_password": True, "error": "Введите пароль 2FA"}
                await client.sign_in(password=password)
                return {"ok": True, "authorized": True}
        return _run(go())
    except Exception as exc:
        return _error(exc)


def sign_in_password(api_id, api_hash, phone, password, session_dir):
    try:
        async def go():
            client = _pending.get("client")
            if client is None:
                client = await _connect(api_id, api_hash, phone, session_dir)
            await client.sign_in(password=password)
            return {"ok": True, "authorized": True}
        return _run(go())
    except Exception as exc:
        return _error(exc)


def is_authorized(api_id, api_hash, session_dir):
    try:
        async def go():
            TelegramClient, _ = _import_telethon()
            path = _session_path(session_dir)
            existing = _pending.get("client")
            if (
                existing is not None
                and _pending.get("api_id") == int(api_id)
                and _pending.get("api_hash") == api_hash
                and getattr(existing, "is_connected", lambda: False)()
            ):
                return {"ok": True, "authorized": bool(await existing.is_user_authorized())}
            if not os.path.exists(path):
                return {"ok": True, "authorized": False}
            client = TelegramClient(_new_session(path), int(api_id), api_hash)
            await client.connect()
            try:
                authorized = await client.is_user_authorized()
            finally:
                await client.disconnect()
            return {"ok": True, "authorized": bool(authorized)}
        return _run(go())
    except Exception as exc:
        return _error(exc)


def logout(session_dir):
    try:
        async def go():
            client = _pending.get("client")
            if client is not None:
                try:
                    await client.log_out()
                except Exception:
                    pass
                try:
                    await client.disconnect()
                except Exception:
                    pass
            _pending["client"] = None
            path = _session_path(session_dir)
            for candidate in (path, path + ".session", os.path.join(session_dir, "session.session")):
                if os.path.exists(candidate):
                    try:
                        os.remove(candidate)
                    except OSError:
                        pass
            return {"ok": True}
        return _run(go())
    except Exception as exc:
        return _error(exc)


def sync(api_id, api_hash, phone, session_dir, channels_json, library_dir, limit=200):
    """Download audio from the selected channels into library/audio.

    Returns {"ok": true, "tracks": [...], "skipped": n, "channels": n}."""
    try:
        channels = json.loads(channels_json) if channels_json else []
        audio_dir = os.path.join(library_dir, "audio")
        os.makedirs(audio_dir, exist_ok=True)
        index_path = os.path.join(library_dir, "index.json")
        known = {}
        if os.path.exists(index_path):
            try:
                with open(index_path, "r", encoding="utf-8") as fh:
                    for track in json.load(fh):
                        if track.get("tg_msg_id"):
                            known[int(track["tg_msg_id"])] = track
            except Exception:
                pass

        async def go():
            client = _pending.get("client")
            if client is None or not getattr(client, "is_connected", lambda: False)():
                client = await _connect(api_id, api_hash, phone, session_dir)
            if not await client.is_user_authorized():
                return {"ok": False, "error": "Требуется вход в Telegram"}
            downloaded = []
            skipped = 0
            for channel in channels:
                try:
                    entity = await client.get_entity(channel)
                except Exception:
                    continue
                async for msg in client.iter_messages(entity, limit=int(limit)):
                    if msg.audio is None and not (
                        msg.document is not None and (msg.document.mime_type or "").startswith("audio/")
                    ):
                        continue
                    msg_id = int(msg.id)
                    existing = known.get(msg_id)
                    if existing is not None:
                        candidate = os.path.join(library_dir, existing.get("path", ""))
                        if os.path.exists(candidate):
                            skipped += 1
                            continue
                    base = os.path.join(audio_dir, f"tg_{msg_id}")
                    try:
                        path = await client.download_media(msg, file=base)
                    except Exception:
                        continue
                    if not path or not os.path.exists(path):
                        continue
                    track_id = f"tg_{msg_id}"
                    track = metadata.make_track(
                        track_id,
                        path,
                        library_dir,
                        fallback_title=(msg.audio.title if msg.audio and msg.audio.title else "") or "",
                        fallback_artist=(msg.audio.performer if msg.audio and msg.audio.performer else "") or "",
                        added_at=int(msg.date.timestamp()) if msg.date else int(time.time()),
                        tg_msg_id=msg_id,
                    )
                    downloaded.append(track)
            if downloaded:
                metadata.write_index(library_dir, downloaded)
            return {"ok": True, "tracks": downloaded, "skipped": skipped, "channels": len(channels)}

        result = _run(go())
        try:
            client = _pending.get("client")
            if client is not None and getattr(client, "is_connected", lambda: False)():
                _run(client.disconnect())
        except Exception:
            pass
        return result
    except Exception as exc:
        return _error(exc)


def list_channels(api_id, api_hash, phone, session_dir):
    try:
        async def go():
            client = await _connect(api_id, api_hash, phone, session_dir)
            if not await client.is_user_authorized():
                return {"ok": False, "error": "Требуется вход в Telegram"}
            result = []
            async for dialog in client.iter_dialogs(limit=200):
                if dialog.is_channel or dialog.is_group:
                    result.append({"id": str(dialog.id), "title": dialog.name, "username": getattr(dialog.entity, "username", None)})
            return {"ok": True, "channels": result}
        return _run(go())
    except Exception as exc:
        return _error(exc)
