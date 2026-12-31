package com.minispot.app.data

import android.content.Context
import android.content.SharedPreferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

private val Context.dataStore by preferencesDataStore(name = "settings")

data class AppSettings(
    val theme: String = "dark",
    val accent: String = "#7C5CFF",
    val quality: String = "best",
    val cacheLimitMb: Int = 512,
    val externalRecs: Boolean = true,
    val recsRefreshHours: Int = 6,
    val syncIntervalHours: Int = 8,
    val tgChannels: List<String> = emptyList(),
    val tgApiId: Int = 0,
    val tgPhone: String = "",
    val aiProvider: String = "tooken",
    val aiBaseUrl: String = "https://tooken.club/v1",
    val aiModel: String = "deepseek-v4.1-flash-1214",
    val autoUpdateYtdlp: Boolean = true,
    val disclaimerAccepted: Boolean = false,
    val lastYtdlpUpdateCheck: Long = 0,
)

class SettingsStore(private val context: Context) {
    private val keys = object : Any() {}
    private val kTheme = stringPreferencesKey("theme")
    private val kAccent = stringPreferencesKey("accent")
    private val kQuality = stringPreferencesKey("quality")
    private val kCache = intPreferencesKey("cache_limit_mb")
    private val kExternalRecs = booleanPreferencesKey("external_recs")
    private val kRecsHours = intPreferencesKey("recs_refresh_hours")
    private val kSyncHours = intPreferencesKey("sync_interval_hours")
    private val kChannels = stringSetPreferencesKey("tg_channels")
    private val kTgApiId = intPreferencesKey("tg_api_id")
    private val kTgPhone = stringPreferencesKey("tg_phone")
    private val kAiProvider = stringPreferencesKey("ai_provider")
    private val kAiBaseUrl = stringPreferencesKey("ai_base_url")
    private val kAiModel = stringPreferencesKey("ai_model")
    private val kAutoUpdate = booleanPreferencesKey("auto_update_ytdlp")
    private val kDisclaimer = booleanPreferencesKey("disclaimer_accepted")
    private val kLastYtdlpCheck = intPreferencesKey("last_ytdlp_check")

    val flow: Flow<AppSettings> = context.dataStore.data.map { p ->
        AppSettings(
            theme = p[kTheme] ?: "dark",
            accent = p[kAccent] ?: "#7C5CFF",
            quality = p[kQuality] ?: "best",
            cacheLimitMb = p[kCache] ?: 512,
            externalRecs = p[kExternalRecs] ?: true,
            recsRefreshHours = p[kRecsHours] ?: 6,
            syncIntervalHours = p[kSyncHours] ?: 8,
            tgChannels = (p[kChannels] ?: emptySet()).sorted(),
            tgApiId = p[kTgApiId] ?: 0,
            tgPhone = p[kTgPhone] ?: "",
            aiProvider = p[kAiProvider] ?: "tooken",
            aiBaseUrl = p[kAiBaseUrl] ?: "https://tooken.club/v1",
            aiModel = p[kAiModel] ?: "deepseek-v4.1-flash-1214",
            autoUpdateYtdlp = p[kAutoUpdate] ?: true,
            disclaimerAccepted = p[kDisclaimer] ?: false,
            lastYtdlpUpdateCheck = (p[kLastYtdlpCheck] ?: 0).toLong(),
        )
    }

    suspend fun current(): AppSettings = flow.first()

    suspend fun update(transform: (AppSettings) -> AppSettings) {
        val next = transform(current())
        context.dataStore.edit { p ->
            p[kTheme] = next.theme
            p[kAccent] = next.accent
            p[kQuality] = next.quality
            p[kCache] = next.cacheLimitMb
            p[kExternalRecs] = next.externalRecs
            p[kRecsHours] = next.recsRefreshHours
            p[kSyncHours] = next.syncIntervalHours
            p[kChannels] = next.tgChannels.toSet()
            p[kTgApiId] = next.tgApiId
            p[kTgPhone] = next.tgPhone
            p[kAiProvider] = next.aiProvider
            p[kAiBaseUrl] = next.aiBaseUrl
            p[kAiModel] = next.aiModel
            p[kAutoUpdate] = next.autoUpdateYtdlp
            p[kDisclaimer] = next.disclaimerAccepted
            p[kLastYtdlpCheck] = next.lastYtdlpUpdateCheck.toInt()
        }
    }

    @Suppress("unused")
    private val marker = keys
}

/** Secrets live only in EncryptedSharedPreferences backed by the Android Keystore. */
class SecureStore(context: Context) {
    private val prefs: SharedPreferences = run {
        val masterKey = MasterKey.Builder(context)
            .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
            .build()
        EncryptedSharedPreferences.create(
            context,
            "minispot_secure",
            masterKey,
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
            EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
        )
    }

    var aiApiKey: String
        get() = prefs.getString("ai_api_key", "") ?: ""
        set(value) = prefs.edit().putString("ai_api_key", value).apply()

    var tgApiHash: String
        get() = prefs.getString("tg_api_hash", "") ?: ""
        set(value) = prefs.edit().putString("tg_api_hash", value).apply()

    fun clearSecrets() {
        prefs.edit().clear().apply()
    }
}

fun maskSecret(secret: String): String = when {
    secret.isBlank() -> ""
    secret.startsWith("sk-") -> "sk-***"
    secret.startsWith("tc_") -> "tc_***"
    secret.length <= 6 -> "***"
    else -> secret.take(3) + "***"
}

object AiProviders {
    data class Provider(val id: String, val label: String, val baseUrl: String, val defaultModel: String)

    val all = listOf(
        Provider("tooken", "tooken", "https://tooken.club/v1", "deepseek-v4.1-flash-1214"),
        Provider("openai", "OpenAI", "https://api.openai.com/v1", "gpt-4o-mini"),
        Provider("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", "openai/gpt-4o-mini"),
        Provider("ollama", "Ollama (локально)", "http://127.0.0.1:11434/v1", "llama3.1"),
        Provider("custom", "Custom", "", ""),
    )

    fun find(id: String): Provider = all.firstOrNull { it.id == id } ?: all.first()

    fun isAllowedBaseUrl(url: String): Boolean {
        val trimmed = url.trim().trimEnd('/')
        if (trimmed.startsWith("https://")) return true
        if (trimmed.startsWith("http://")) {
            val host = trimmed.removePrefix("http://").substringBefore('/').substringBefore(':')
            return host == "localhost" || host == "127.0.0.1" || host == "10.0.2.2"
        }
        return false
    }
}
