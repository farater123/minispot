package com.minispot.app.bridge

import com.chaquo.python.PyObject
import com.chaquo.python.Python
import com.minispot.app.data.AiTag
import com.minispot.app.data.RecCandidate
import com.minispot.app.data.SearchResult
import com.minispot.app.data.StreamInfo
import com.minispot.app.data.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer

data class BridgeResult<T>(val ok: Boolean, val value: T? = null, val error: String? = null, val raw: JsonObject? = null)

/** Thin JSON-over-Chaquopy wrapper. Never called on the main thread. */
object PythonBridge {
    private val json = Json { ignoreUnknownKeys = true; isLenient = true; encodeDefaults = true }

    private fun module(name: String): PyObject = Python.getInstance().getModule(name)

    private fun callJson(moduleName: String, fn: String, vararg args: Any?): JsonObject {
        val result = module(moduleName).callAttr(fn, *args).toJava(String::class.java)
        return json.parseToJsonElement(result).jsonObject
    }

    fun configure(pylibDir: String) {
        runCatching { module("minispot.ytdlp_bridge").callAttr("configure", pylibDir) }
    }

    private fun JsonObject.str(key: String): String? =
        this[key]?.takeIf { it !is kotlinx.serialization.json.JsonNull }?.jsonPrimitive?.content

    private fun JsonObject.bool(key: String): Boolean = this[key]?.jsonPrimitive?.booleanOrNull ?: false
    private fun JsonObject.int(key: String): Int = this[key]?.jsonPrimitive?.intOrNull ?: 0
    private fun JsonObject.long(key: String): Long = this[key]?.jsonPrimitive?.longOrNull ?: 0L

    // ---------- yt-dlp ----------

    suspend fun search(query: String, limit: Int = 10): BridgeResult<List<SearchResult>> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "search", query, limit)
            if (!obj.bool("ok")) return@runCatching BridgeResult<List<SearchResult>>(false, error = obj.str("error") ?: "Ошибка поиска")
            val items = obj["results"]?.jsonArray?.mapNotNull { el ->
                val o = el.jsonObject
                val url = o.str("url") ?: return@mapNotNull null
                if (url.isBlank()) return@mapNotNull null
                SearchResult(
                    title = o.str("title") ?: "Без названия",
                    artist = o.str("artist") ?: "Неизвестный исполнитель",
                    url = url,
                    duration = o.int("duration"),
                    thumbnail = o.str("thumbnail"),
                    id = o.str("id") ?: "",
                )
            } ?: emptyList()
            BridgeResult(true, items, raw = obj)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun searchWithViews(query: String, limit: Int = 10): BridgeResult<List<RecCandidate>> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "search", query, limit)
            if (!obj.bool("ok")) return@runCatching BridgeResult<List<RecCandidate>>(false, error = obj.str("error") ?: "Ошибка поиска")
            val items = obj["results"]?.jsonArray?.mapNotNull { el ->
                val o = el.jsonObject
                val url = o.str("url") ?: return@mapNotNull null
                RecCandidate(
                    title = o.str("title") ?: "Без названия",
                    artist = o.str("artist") ?: "Неизвестный исполнитель",
                    url = url,
                    duration = o.int("duration"),
                    thumbnail = o.str("thumbnail"),
                    viewCount = o.long("view_count"),
                    query = query,
                )
            } ?: emptyList()
            BridgeResult(true, items)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun streamUrl(url: String): BridgeResult<StreamInfo> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "stream_url", url)
            if (!obj.bool("ok")) return@runCatching BridgeResult<StreamInfo>(false, error = obj.str("error") ?: "Не удалось открыть поток")
            val s = obj["stream"]?.jsonObject ?: return@runCatching BridgeResult<StreamInfo>(false, error = "Пустой ответ yt-dlp")
            val headers = s["headers"]?.jsonObject?.mapValues { it.value.jsonPrimitive.content } ?: emptyMap()
            BridgeResult(
                true,
                StreamInfo(
                    url = s.str("url") ?: "",
                    headers = headers,
                    title = s.str("title") ?: "Онлайн-трек",
                    artist = s.str("artist") ?: "Интернет",
                    duration = s.int("duration"),
                    thumbnail = s.str("thumbnail"),
                ),
            )
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun download(url: String, libraryDir: String, quality: String = "best"): BridgeResult<Track> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "download", url, libraryDir, quality)
            if (!obj.bool("ok")) return@runCatching BridgeResult<Track>(false, error = obj.str("error") ?: "Не удалось скачать")
            val t = obj["track"]?.jsonObject?.let { parseTrack(it) }
                ?: return@runCatching BridgeResult<Track>(false, error = "Некорректные метаданные")
            BridgeResult(true, t)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun playlistEntries(url: String, limit: Int = 100): BridgeResult<List<SearchResult>> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "playlist_entries", url, limit)
            if (!obj.bool("ok")) return@runCatching BridgeResult<List<SearchResult>>(false, error = obj.str("error") ?: "Ошибка")
            val items = obj["results"]?.jsonArray?.mapNotNull { el ->
                val o = el.jsonObject
                SearchResult(
                    title = o.str("title") ?: "Без названия",
                    artist = o.str("artist") ?: "Неизвестный исполнитель",
                    url = o.str("url") ?: "",
                    duration = o.int("duration"),
                    thumbnail = o.str("thumbnail"),
                    id = o.str("id") ?: "",
                )
            } ?: emptyList()
            BridgeResult(true, items)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun ytdlpVersion(): BridgeResult<String> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "version")
            if (!obj.bool("ok")) BridgeResult<String>(false, error = obj.str("error")) else BridgeResult(true, obj.str("version") ?: "unknown")
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun ytdlpUpdate(pylibDir: String): BridgeResult<String> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "update", pylibDir)
            if (!obj.bool("ok")) BridgeResult<String>(false, error = obj.str("error")) else BridgeResult(true, obj.str("version") ?: "unknown")
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun matchTrack(title: String, artist: String, duration: Int): BridgeResult<SearchResult?> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.ytdlp_bridge", "match_track", title, artist, duration)
            if (!obj.bool("ok")) return@runCatching BridgeResult<SearchResult?>(false, error = obj.str("error"))
            val match = obj["match"]?.takeIf { it !is kotlinx.serialization.json.JsonNull }?.jsonObject
            if (match == null) BridgeResult<SearchResult?>(true, null)
            else BridgeResult<SearchResult?>(
                true,
                SearchResult(
                    title = match.str("title") ?: title,
                    artist = match.str("artist") ?: artist,
                    url = match.str("url") ?: "",
                    duration = match.int("duration"),
                    thumbnail = match.str("thumbnail"),
                    id = match.str("id") ?: "",
                ),
            )
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    // ---------- Telegram ----------

    suspend fun tgSendCode(apiId: Int, apiHash: String, phone: String, sessionDir: String): BridgeResult<Boolean> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.telegram_sync", "send_code", apiId, apiHash, phone, sessionDir)
            if (!obj.bool("ok")) BridgeResult(false, error = obj.str("error"))
            else BridgeResult(true, obj.bool("authorized"), raw = obj)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun tgSignIn(apiId: Int, apiHash: String, phone: String, code: String, phoneCodeHash: String, password: String, sessionDir: String): BridgeResult<Boolean> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.telegram_sync", "sign_in", apiId, apiHash, phone, code, phoneCodeHash, password, sessionDir)
            if (!obj.bool("ok")) BridgeResult(false, error = obj.str("error"), raw = obj)
            else BridgeResult(true, obj.bool("authorized"), raw = obj)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun tgSignInPassword(apiId: Int, apiHash: String, phone: String, password: String, sessionDir: String): BridgeResult<Boolean> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.telegram_sync", "sign_in_password", apiId, apiHash, phone, password, sessionDir)
            if (!obj.bool("ok")) BridgeResult(false, error = obj.str("error")) else BridgeResult(true, obj.bool("authorized"))
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun tgIsAuthorized(apiId: Int, apiHash: String, sessionDir: String): BridgeResult<Boolean> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.telegram_sync", "is_authorized", apiId, apiHash, sessionDir)
            if (!obj.bool("ok")) BridgeResult(false, error = obj.str("error")) else BridgeResult(true, obj.bool("authorized"))
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun tgLogout(sessionDir: String): BridgeResult<Boolean> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.telegram_sync", "logout", sessionDir)
            if (!obj.bool("ok")) BridgeResult(false, error = obj.str("error")) else BridgeResult(true, true)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun tgListChannels(apiId: Int, apiHash: String, phone: String, sessionDir: String): BridgeResult<List<Pair<String, String>>> = withContext(Dispatchers.IO) {
        runCatching {
            val obj = callJson("minispot.telegram_sync", "list_channels", apiId, apiHash, phone, sessionDir)
            if (!obj.bool("ok")) return@runCatching BridgeResult<List<Pair<String, String>>>(false, error = obj.str("error"))
            val list = obj["channels"]?.jsonArray?.map { el ->
                val o = el.jsonObject
                (o.str("id") ?: "") to (o.str("title") ?: "")
            } ?: emptyList()
            BridgeResult(true, list)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    suspend fun tgSync(apiId: Int, apiHash: String, phone: String, sessionDir: String, channels: List<String>, libraryDir: String, limit: Int = 200): BridgeResult<List<Track>> = withContext(Dispatchers.IO) {
        runCatching {
            val channelsJson = json.encodeToString(kotlinx.serialization.builtins.ListSerializer(String.serializer()), channels)
            val obj = callJson("minispot.telegram_sync", "sync", apiId, apiHash, phone, sessionDir, channelsJson, libraryDir, limit)
            if (!obj.bool("ok")) return@runCatching BridgeResult<List<Track>>(false, error = obj.str("error"))
            val tracks = obj["tracks"]?.jsonArray?.mapNotNull { parseTrack(it.jsonObject) } ?: emptyList()
            BridgeResult(true, tracks, raw = obj)
        }.getOrElse { BridgeResult(false, error = humanError(it)) }
    }

    private fun parseTrack(o: JsonObject): Track {
        val id = o.str("id") ?: ""
        if (id.isBlank()) return Track(id = "", title = "")
        return Track(
            id = id,
            title = o.str("title") ?: "",
            artist = o.str("artist") ?: "",
            album = o.str("album"),
            duration = o.int("duration"),
            path = o.str("path") ?: "",
            coverPath = o.str("cover_path"),
            addedAt = o.long("added_at"),
            tgMsgId = o.long("tg_msg_id"),
        )
    }

    private fun humanError(t: Throwable): String {
        val msg = t.message ?: t.javaClass.simpleName
        return if (msg.contains("chaquopy", true) || msg.contains("Python", true)) {
            "Python-модуль недоступен: $msg"
        } else {
            "Ошибка: $msg"
        }
    }
}
