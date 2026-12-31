package com.minispot.app.ui

import android.content.Intent
import android.provider.Settings as AndroidSettings
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.minispot.app.BuildConfig
import com.minispot.app.MinispotApp
import com.minispot.app.ai.AiConfig
import com.minispot.app.ai.AiResult
import com.minispot.app.bridge.PythonBridge
import com.minispot.app.data.AiProviders
import com.minispot.app.data.AppSettings
import com.minispot.app.data.maskSecret
import kotlinx.coroutines.launch

@Composable
fun SettingsScreen(app: MinispotApp, settings: AppSettings) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var message by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    fun runBusy(block: suspend () -> Unit) {
        scope.launch {
            busy = true
            error = null
            try {
                block()
            } catch (e: Exception) {
                error = e.message ?: "Ошибка"
            }
            busy = false
        }
    }

    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text("Настройки", fontSize = 20.sp, fontWeight = FontWeight.Bold)
        if (busy) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(8.dp))
                Text("Выполняется…", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        if (message.isNotBlank()) Text(message, fontSize = 13.sp, color = MaterialTheme.colorScheme.primary)
        error?.let { Text(it, fontSize = 13.sp, color = MaterialTheme.colorScheme.error) }

        TelegramSection(app, settings, ::runBusy, { message = it }, { error = it }, context)
        AiSection(app, settings, ::runBusy, { message = it }, { error = it })
        YtdlpSection(app, ::runBusy, { message = it }, { error = it })
        AppearanceSection(app, settings)
        CacheSection(app, settings, { message = it })
        RecommendationsSection(app, settings)
        AboutSection(app)
        Spacer(Modifier.height(16.dp))
    }
}

@Composable
private fun SectionCard(title: String, content: @Composable () -> Unit) {
    Card(
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        shape = RoundedCornerShape(14.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(title, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            content()
        }
    }
}

@Composable
private fun TelegramSection(
    app: MinispotApp,
    settings: AppSettings,
    runBusy: (suspend () -> Unit) -> Unit,
    onMessage: (String) -> Unit,
    onError: (String?) -> Unit,
    context: android.content.Context,
) {
    val scope = rememberCoroutineScope()
    var apiId by remember { mutableStateOf(if (settings.tgApiId > 0) settings.tgApiId.toString() else "") }
    var apiHash by remember { mutableStateOf(app.secure.tgApiHash) }
    var phone by remember { mutableStateOf(settings.tgPhone) }
    var code by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var phoneCodeHash by remember { mutableStateOf("") }
    var authorized by remember { mutableStateOf<Boolean?>(null) }
    var needPassword by remember { mutableStateOf(false) }
    var channels by remember { mutableStateOf<List<Pair<String, String>>>(emptyList()) }

    fun saveCreds() {
        val id = apiId.trim().toIntOrNull() ?: 0
        app.secure.tgApiHash = apiHash.trim()
        scope.launch { app.settings.update { it.copy(tgApiId = id, tgPhone = phone.trim()) } }
    }

    SectionCard("Telegram (user-аккаунт, Telethon)") {
        Text("api_id и api_hash с my.telegram.org. Пароль/код не сохраняются и не логируются.", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedTextField(apiId, { apiId = it.filter { c -> c.isDigit() } }, label = { Text("api_id") }, singleLine = true, modifier = Modifier.fillMaxWidth(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
        OutlinedTextField(apiHash, { apiHash = it }, label = { Text("api_hash") }, singleLine = true, modifier = Modifier.fillMaxWidth())
        OutlinedTextField(phone, { phone = it }, label = { Text("Телефон (+7...)") }, singleLine = true, modifier = Modifier.fillMaxWidth(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Button(
                onClick = {
                    saveCreds()
                    runBusy {
                        val id = apiId.trim().toIntOrNull() ?: 0
                        val res = PythonBridge.tgSendCode(id, apiHash.trim(), phone.trim(), app.repository.tgDir.absolutePath)
                        if (!res.ok) {
                            onError(res.error)
                        } else {
                            authorized = res.value
                            if (res.value == true) onMessage("Уже выполнен вход") else {
                                phoneCodeHash = res.raw?.get("phone_code_hash")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content } ?: ""
                                onMessage("Код отправлен в Telegram")
                            }
                        }
                    }
                },
                enabled = apiId.isNotBlank() && apiHash.isNotBlank() && phone.isNotBlank(),
            ) { Text("Отправить код") }
            OutlinedButton(
                onClick = {
                    saveCreds()
                    runBusy {
                        val id = apiId.trim().toIntOrNull() ?: 0
                        val res = PythonBridge.tgIsAuthorized(id, apiHash.trim(), app.repository.tgDir.absolutePath)
                        authorized = res.value
                        if (res.value == true) {
                            val ch = PythonBridge.tgListChannels(id, apiHash.trim(), phone.trim(), app.repository.tgDir.absolutePath)
                            if (ch.ok) channels = ch.value.orEmpty()
                            onMessage("Вход выполнен")
                        } else onMessage("Требуется вход")
                    }
                },
            ) { Text("Проверить вход") }
        }
        if (authorized == false) {
            OutlinedTextField(code, { code = it.filter { c -> c.isDigit() } }, label = { Text("Код из Telegram") }, singleLine = true, modifier = Modifier.fillMaxWidth(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
            if (needPassword) {
                OutlinedTextField(password, { password = it }, label = { Text("Пароль 2FA") }, singleLine = true, visualTransformation = PasswordVisualTransformation(), modifier = Modifier.fillMaxWidth(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Button(
                    onClick = {
                        runBusy {
                            val id = apiId.trim().toIntOrNull() ?: 0
                            val res = PythonBridge.tgSignIn(id, apiHash.trim(), phone.trim(), code.trim(), phoneCodeHash, password, app.repository.tgDir.absolutePath)
                            val raw = res.raw
                            val need = raw?.get("need_password")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content == "true" } ?: false
                            if (!res.ok) {
                                needPassword = need
                                onError(res.error)
                            } else {
                                authorized = true
                                needPassword = false
                                password = ""
                                onMessage("Вход выполнен")
                                val ch = PythonBridge.tgListChannels(id, apiHash.trim(), phone.trim(), app.repository.tgDir.absolutePath)
                                if (ch.ok) channels = ch.value.orEmpty()
                            }
                        }
                    },
                    enabled = code.isNotBlank() && phoneCodeHash.isNotBlank(),
                ) { Text("Войти") }
                if (needPassword) {
                    OutlinedButton(
                        onClick = {
                            runBusy {
                                val id = apiId.trim().toIntOrNull() ?: 0
                                val res = PythonBridge.tgSignInPassword(id, apiHash.trim(), phone.trim(), password, app.repository.tgDir.absolutePath)
                                if (!res.ok) onError(res.error) else {
                                    authorized = true; needPassword = false; password = ""
                                    onMessage("Вход выполнен")
                                }
                            }
                        },
                        enabled = password.isNotBlank(),
                    ) { Text("Войти с паролем") }
                }
            }
        }
        if (channels.isNotEmpty()) {
            Text("Каналы для синхронизации", fontSize = 12.sp, fontWeight = FontWeight.Medium)
            channels.forEach { (id, title) ->
                val selected = id in settings.tgChannels
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(
                        checked = selected,
                        onCheckedChange = { checked ->
                            scope.launch {
                                app.settings.update { s ->
                                    s.copy(tgChannels = if (checked) (s.tgChannels + id).distinct() else s.tgChannels.filter { it != id })
                                }
                            }
                        },
                    )
                    Text(title, fontSize = 13.sp)
                }
            }
        }
        if (settings.tgChannels.isNotEmpty()) {
            Text("Выбрано каналов: ${settings.tgChannels.size}", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Button(
                onClick = {
                    saveCreds()
                    runBusy {
                        val id = apiId.trim().toIntOrNull() ?: 0
                        val res = PythonBridge.tgSync(id, apiHash.trim(), phone.trim(), app.repository.tgDir.absolutePath, settings.tgChannels, app.repository.libraryDir.absolutePath, 200)
                        if (!res.ok) onError(res.error) else {
                            app.repository.refreshLibraryFromDisk()
                            onMessage("Синхронизировано: новых треков ${res.value?.size ?: 0}")
                        }
                    }
                },
                enabled = settings.tgChannels.isNotEmpty() && authorized != false,
            ) { Text("Синхронизировать") }
            OutlinedButton(
                onClick = {
                    runBusy {
                        PythonBridge.tgLogout(app.repository.tgDir.absolutePath)
                        authorized = false
                        channels = emptyList()
                        onMessage("Выход выполнен, сессия удалена")
                    }
                },
            ) { Text("Выйти") }
        }
        OutlinedButton(onClick = {
            runCatching {
                context.startActivity(Intent(AndroidSettings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:${context.packageName}")))
            }
        }) { Text("Настройки батареи (отключить оптимизацию)") }
    }
}

@Composable
private fun AiSection(
    app: MinispotApp,
    settings: AppSettings,
    runBusy: (suspend () -> Unit) -> Unit,
    onMessage: (String) -> Unit,
    onError: (String?) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var provider by remember { mutableStateOf(settings.aiProvider) }
    var baseUrl by remember { mutableStateOf(settings.aiBaseUrl) }
    var model by remember { mutableStateOf(settings.aiModel) }
    var key by remember { mutableStateOf(app.secure.aiApiKey) }
    var providerMenu by remember { mutableStateOf(false) }
    var showKey by remember { mutableStateOf(false) }

    fun save(block: () -> Unit = {}) {
        app.secure.aiApiKey = key.trim()
        scope.launch {
            app.settings.update { it.copy(aiProvider = provider, aiBaseUrl = baseUrl.trim(), aiModel = model.trim()) }
        }
        block()
    }

    SectionCard("ИИ (прямой HTTP к провайдеру)") {
        Text("Ключ хранится в EncryptedSharedPreferences (Android Keystore). В логах маскируется: ${maskSecret(key)}", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Column {
            OutlinedButton(onClick = { providerMenu = true }) {
                Text("Провайдер: ${AiProviders.find(provider).label}")
            }
            DropdownMenu(expanded = providerMenu, onDismissRequest = { providerMenu = false }) {
                AiProviders.all.forEach { p ->
                    DropdownMenuItem(
                        text = { Text(p.label) },
                        onClick = {
                            providerMenu = false
                            provider = p.id
                            if (p.baseUrl.isNotBlank()) baseUrl = p.baseUrl
                            if (p.defaultModel.isNotBlank()) model = p.defaultModel
                            save()
                        },
                    )
                }
            }
        }
        OutlinedTextField(baseUrl, { baseUrl = it }, label = { Text("base_url") }, singleLine = true, modifier = Modifier.fillMaxWidth())
        OutlinedTextField(model, { model = it }, label = { Text("Модель") }, singleLine = true, modifier = Modifier.fillMaxWidth())
        OutlinedTextField(
            key,
            { key = it },
            label = { Text("API-ключ") },
            singleLine = true,
            visualTransformation = if (showKey) androidx.compose.ui.text.input.VisualTransformation.None else PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
            trailingIcon = { TextButton(onClick = { showKey = !showKey }) { Text(if (showKey) "Скрыть" else "Показать", fontSize = 11.sp) } },
        )
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Button(onClick = {
                save()
                runBusy {
                    val cfg = AiConfig(provider, baseUrl.trim(), model.trim(), key.trim())
                    when (val r = app.ai.checkConnection(cfg)) {
                        is AiResult.Ok -> onMessage(r.value)
                        is AiResult.Error -> onError(r.message)
                    }
                }
            }) { Text("Проверить") }
            OutlinedButton(onClick = {
                save()
                runBusy {
                    val cfg = AiConfig(provider, baseUrl.trim(), model.trim(), key.trim())
                    when (val r = app.repository.aiCategorize(app.ai, cfg)) {
                        is AiResult.Ok -> onMessage("Категоризировано треков: ${r.value}")
                        is AiResult.Error -> onError(r.message)
                    }
                }
            }) { Text("Категоризировать") }
        }
    }
}

@Composable
private fun YtdlpSection(
    app: MinispotApp,
    runBusy: (suspend () -> Unit) -> Unit,
    onMessage: (String) -> Unit,
    onError: (String?) -> Unit,
) {
    var version by remember { mutableStateOf("") }
    SectionCard("yt-dlp") {
        Text(if (version.isBlank()) "Версия не запрошена" else "Версия: $version", fontSize = 13.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            OutlinedButton(onClick = {
                runBusy {
                    val res = PythonBridge.ytdlpVersion()
                    if (res.ok) {
                        version = res.value ?: "unknown"
                        onMessage("yt-dlp ${res.value}")
                    } else onError(res.error)
                }
            }) { Text("Проверить версию") }
            Button(onClick = {
                runBusy {
                    val res = PythonBridge.ytdlpUpdate(app.repository.pylibDir.absolutePath)
                    if (res.ok) {
                        version = res.value ?: "unknown"
                        onMessage("yt-dlp обновлён до ${res.value}")
                    } else onError(res.error)
                }
            }) { Text("Обновить") }
        }
        Text("Обновление скачивает свежий yt-dlp с GitHub в папку данных приложения (filesDir/pylib).", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun AppearanceSection(app: MinispotApp, settings: AppSettings) {
    val scope = rememberCoroutineScope()
    SectionCard("Внешний вид") {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf("dark" to "Тёмная", "light" to "Светлая", "system" to "Системная").forEach { (id, label) ->
                FilterChip(
                    selected = settings.theme == id,
                    onClick = { scope.launch { app.settings.update { it.copy(theme = id) } } },
                    label = { Text(label, fontSize = 12.sp) },
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Акцент:", fontSize = 12.sp)
            listOf("#7C5CFF", "#4CC9F0", "#F72585", "#43AA8B", "#FFB703").forEach { hex ->
                FilterChip(
                    selected = settings.accent.equals(hex, ignoreCase = true),
                    onClick = { scope.launch { app.settings.update { it.copy(accent = hex) } } },
                    label = { Text(hex) },
                )
            }
        }
    }
}

@Composable
private fun CacheSection(app: MinispotApp, settings: AppSettings, onMessage: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    var size by remember { mutableStateOf(app.repository.cacheSizeBytes()) }
    var qualityMenu by remember { mutableStateOf(false) }
    SectionCard("Кэш и качество") {
        Text("Кэш потоков и рекомендаций: ${formatBytes(size)}", fontSize = 13.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            OutlinedButton(onClick = { size = app.repository.cacheSizeBytes() }) { Text("Обновить размер") }
            OutlinedButton(onClick = {
                scope.launch {
                    app.repository.clearCaches()
                    size = app.repository.cacheSizeBytes()
                    onMessage("Кэш очищен")
                }
            }) { Text("Очистить кэш") }
        }
        Column {
            OutlinedButton(onClick = { qualityMenu = true }) { Text("Качество: ${settings.quality}") }
            DropdownMenu(expanded = qualityMenu, onDismissRequest = { qualityMenu = false }) {
                listOf("best", "320", "192", "128").forEach { q ->
                    DropdownMenuItem(text = { Text(q) }, onClick = {
                        qualityMenu = false
                        scope.launch { app.settings.update { it.copy(quality = q) } }
                    })
                }
            }
        }
        Text("Лимит кэша потоков: 512 МБ (LRU). Скачанные треки в кэш не входят.", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun RecommendationsSection(app: MinispotApp, settings: AppSettings) {
    val scope = rememberCoroutineScope()
    SectionCard("Рекомендации") {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Внешние кандидаты (yt-dlp search)", modifier = Modifier.weight(1f), fontSize = 13.sp)
            Switch(
                checked = settings.externalRecs,
                onCheckedChange = { checked -> scope.launch { app.settings.update { it.copy(externalRecs = checked) } } },
            )
        }
        Text("Свежесть кэша: ${settings.recsRefreshHours} ч", fontSize = 13.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf(3, 6, 12, 24).forEach { h ->
                FilterChip(
                    selected = settings.recsRefreshHours == h,
                    onClick = { scope.launch { app.settings.update { it.copy(recsRefreshHours = h) } } },
                    label = { Text("$h ч", fontSize = 12.sp) },
                )
            }
        }
        OutlinedButton(onClick = {
            scope.launch {
                app.repository.clearCaches()
            }
        }) { Text("Сбросить кэш рекомендаций") }
        Text("Сигналы: история, лайки, плейлисты, ИИ-теги. История никуда не отправляется; внешние запросы — только анонимные yt-dlp search.", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun AboutSection(app: MinispotApp) {
    SectionCard("О приложении") {
        Text("minispot ${BuildConfig.VERSION_NAME} (Android)", fontWeight = FontWeight.Medium)
        Text(
            "Локальная библиотека: ${app.repository.libraryDir.absolutePath}\n" +
                "Данные приложения удаляются вместе с приложением (sandbox).\n" +
                "Без телеметрии и рекламы. Стрим с YouTube и импорт — на ваш риск; см. DISCLAIMER.md в репозитории.",
            fontSize = 11.sp,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
