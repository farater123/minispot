package com.minispot.app.ai

import com.minispot.app.data.AiProviders
import com.minispot.app.data.AiTag
import com.minispot.app.data.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.concurrent.TimeUnit

data class AiConfig(val provider: String, val baseUrl: String, val model: String, val apiKey: String)

sealed class AiResult<out T> {
    data class Ok<T>(val value: T) : AiResult<T>()
    data class Error(val message: String) : AiResult<Nothing>()
}

/** Direct HTTP AI client; the key never leaves the device except to the chosen provider. */
class AiClient {
    private val json = Json { ignoreUnknownKeys = true; isLenient = true }
    private val http = OkHttpClient.Builder()
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(90, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .build()

    private fun endpoint(config: AiConfig): String? {
        val base = config.baseUrl.trim().trimEnd('/')
        if (base.isEmpty() || !AiProviders.isAllowedBaseUrl(base)) return null
        return if (base.endsWith("/chat/completions")) base else "$base/chat/completions"
    }

    private fun chat(config: AiConfig, messages: List<Pair<String, String>>, maxTokens: Int = 1200): AiResult<String> {
        if (config.apiKey.isBlank() && config.provider != "ollama") {
            return AiResult.Error("Не задан API-ключ")
        }
        val url = endpoint(config) ?: return AiResult.Error("Некорректный base_url (нужен HTTPS или localhost)")
        if (config.model.isBlank()) return AiResult.Error("Не задана модель")
        val body = buildJsonObject {
            put("model", config.model)
            put("temperature", 0.2)
            put("max_tokens", maxTokens)
            put("messages", buildJsonArray {
                messages.forEach { (role, content) ->
                    add(buildJsonObject {
                        put("role", role)
                        put("content", content)
                    })
                }
            })
        }.toString().toRequestBody("application/json".toMediaType())
        val request = Request.Builder()
            .url(url)
            .header("Authorization", "Bearer ${config.apiKey}")
            .header("Content-Type", "application/json")
            .header("User-Agent", "minispot-android")
            .post(body)
            .build()
        return try {
            http.newCall(request).execute().use { resp ->
                val text = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    val msg = if (resp.code == 401 || resp.code == 403) "Проверьте API-ключ" else "Провайдер вернул ${resp.code}"
                    return AiResult.Error(msg)
                }
                if (text.length > 2_000_000) return AiResult.Error("Слишком большой ответ")
                val root = json.parseToJsonElement(text).jsonObject
                val content = root["choices"]?.jsonArray?.firstOrNull()?.jsonObject
                    ?.get("message")?.jsonObject?.get("content")?.jsonPrimitive?.contentOrNull
                if (content.isNullOrBlank()) AiResult.Error("Пустой ответ модели") else AiResult.Ok(content)
            }
        } catch (e: IOException) {
            AiResult.Error("Нет соединения с провайдером ИИ")
        } catch (e: Exception) {
            AiResult.Error("Некорректный ответ провайдера")
        }
    }

    suspend fun checkConnection(config: AiConfig): AiResult<String> = withContext(Dispatchers.IO) {
        when (val r = chat(config, listOf("user" to "Ответь одним словом: ok"), maxTokens = 8)) {
            is AiResult.Ok -> AiResult.Ok("Соединение работает")
            is AiResult.Error -> r
        }
    }

    suspend fun categorize(config: AiConfig, tracks: List<Track>): AiResult<Map<String, AiTag>> = withContext(Dispatchers.IO) {
        val out = HashMap<String, AiTag>()
        for (batch in tracks.chunked(30)) {
            val list = batch.joinToString("\n") { "${it.id}\t${it.displayTitle()}\t${it.displayArtist()}" }
            val prompt = "Ты музыкальный классификатор. Для каждого трека (id\\tназвание\\tисполнитель) верни СТРОГО JSON без пояснений: " +
                "{\"items\":[{\"id\":\"...\",\"genres\":[\"жанр\"],\"moods\":[\"настроение\"]}]}. Жанры и настроения — короткие, 1–3 на трек. Треки:\n$list"
            when (val r = chat(config, listOf("user" to prompt), maxTokens = 2000)) {
                is AiResult.Error -> return@withContext r
                is AiResult.Ok -> {
                    val parsed = parseTags(r.value)
                    if (parsed.isEmpty()) return@withContext AiResult.Error("Модель вернула неожиданный формат")
                    out.putAll(parsed.filterKeys { id -> batch.any { it.id == id } })
                }
            }
        }
        AiResult.Ok(out)
    }

    private fun parseTags(content: String): Map<String, AiTag> {
        val start = content.indexOf('{')
        val end = content.lastIndexOf('}')
        if (start < 0 || end <= start) return emptyMap()
        return runCatching {
            val root = json.parseToJsonElement(content.substring(start, end + 1)).jsonObject
            val items = root["items"] as? JsonArray ?: return emptyMap()
            val out = HashMap<String, AiTag>()
            for (el in items) {
                val o = el.jsonObject
                val id = o["id"]?.jsonPrimitive?.contentOrNull ?: continue
                val genres = (o["genres"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.contentOrNull }?.take(4) ?: emptyList()
                val moods = (o["moods"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.contentOrNull }?.take(4) ?: emptyList()
                out[id] = AiTag(genres, moods)
            }
            out
        }.getOrDefault(emptyMap())
    }

    suspend fun searchLibrary(config: AiConfig, query: String, tracks: List<Track>): AiResult<List<Pair<String, String>>> = withContext(Dispatchers.IO) {
        val list = tracks.take(400).joinToString("\n") { "${it.id}\t${it.displayTitle()}\t${it.displayArtist()}" }
        val prompt = "Пользователь ищет трек по описанию: \"$query\". Вот библиотека (id\\tназвание\\tисполнитель):\n$list\n" +
            "Верни СТРОГО JSON {\"matches\":[{\"id\":\"...\",\"reason\":\"почему подходит\"}],\"need_clarification\":\"\"} — 1–3 лучших кандидата или пустой matches и уточняющий вопрос."
        when (val r = chat(config, listOf("user" to prompt), maxTokens = 800)) {
            is AiResult.Error -> r
            is AiResult.Ok -> {
                val parsed = parseMatches(r.value)
                AiResult.Ok(parsed)
            }
        }
    }

    private fun parseMatches(content: String): List<Pair<String, String>> {
        val start = content.indexOf('{')
        val end = content.lastIndexOf('}')
        if (start < 0 || end <= start) return emptyList()
        return runCatching {
            val root = json.parseToJsonElement(content.substring(start, end + 1)).jsonObject
            val items = root["matches"] as? JsonArray ?: return emptyList()
            items.mapNotNull { el ->
                val o = el.jsonObject
                val id = o["id"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
                id to (o["reason"]?.jsonPrimitive?.contentOrNull ?: "")
            }
        }.getOrDefault(emptyList())
    }

    @Suppress("unused")
    private fun unusedPrimitive() = JsonPrimitive("")
}
