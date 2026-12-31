package com.minispot.app.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.QueueMusic
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.minispot.app.MinispotApp
import com.minispot.app.ai.AiConfig
import com.minispot.app.ai.AiResult
import com.minispot.app.bridge.PythonBridge
import com.minispot.app.data.ImportParsing
import com.minispot.app.data.AppSettings
import com.minispot.app.data.Search
import com.minispot.app.data.SearchResult
import com.minispot.app.data.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class SearchTab(val label: String) { Ytdlp("yt-dlp"), Link("Ссылка"), Ai("ИИ") }

@Composable
fun SearchScreen(app: MinispotApp, tracks: List<Track>, settings: AppSettings) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var tab by remember { mutableStateOf(SearchTab.Ytdlp) }
    var query by remember { mutableStateOf("") }
    var link by remember { mutableStateOf("") }
    var aiQuery by remember { mutableStateOf("") }
    var loading by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var results by remember { mutableStateOf<List<SearchResult>>(emptyList()) }
    var busyUrl by remember { mutableStateOf<String?>(null) }
    var aiMatches by remember { mutableStateOf<List<Pair<Track, String>>>(emptyList()) }
    var lastAiQuery by remember { mutableStateOf("") }

    fun playResult(result: SearchResult) {
        scope.launch {
            error = null
            status = "Получаю поток…"
            busyUrl = result.url
            val res = PythonBridge.streamUrl(result.url)
            busyUrl = null
            status = ""
            val info = res.value
            if (res.ok && info != null && info.url.isNotBlank()) {
                app.playback.playStream(result, info)
            } else {
                error = res.error ?: "Не удалось открыть поток"
            }
        }
    }

    fun downloadResult(result: SearchResult, enqueue: Boolean = false) {
        scope.launch {
            error = null
            busyUrl = result.url
            status = "Скачиваю «${result.title}»…"
            val res = PythonBridge.download(result.url, app.repository.libraryDir.absolutePath, app.settings.current().quality)
            val track = res.value
            if (res.ok && track != null) {
                app.repository.upsertTrack(track)
                app.repository.refreshLibraryFromDisk()
                if (enqueue) app.playback.enqueue(track)
                status = if (enqueue) "Добавлено в очередь: ${track.displayTitle()}" else "Скачано: ${track.displayTitle()}"
            } else {
                error = res.error ?: "Не удалось скачать"
                status = ""
            }
            busyUrl = null
        }
    }

    val csvPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            error = null
            loading = true
            val text = withContext(Dispatchers.IO) {
                runCatching { context.contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() } ?: "" }.getOrDefault("")
            }
            val rows = ImportParsing.parseCsv(text)
            if (rows.isEmpty()) {
                error = "Не удалось прочитать строки из файла"
                loading = false
                return@launch
            }
            var done = 0
            var failed = 0
            for ((idx, row) in rows.withIndex()) {
                status = "Матчинг ${idx + 1}/${rows.size}: ${row.title}"
                val match = PythonBridge.matchTrack(row.title, row.artist, row.duration)
                val found = match.value
                if (match.ok && found != null && found.url.isNotBlank()) {
                    val res = PythonBridge.download(found.url, app.repository.libraryDir.absolutePath, app.settings.current().quality)
                    val track = res.value
                    if (res.ok && track != null) {
                        app.repository.upsertTrack(track)
                        done++
                    } else failed++
                } else failed++
            }
            app.repository.refreshLibraryFromDisk()
            loading = false
            status = "Импорт завершён: скачано $done, не найдено/ошибок $failed"
        }
    }

    Column(Modifier.fillMaxSize().padding(horizontal = 12.dp)) {
        Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            SearchTab.entries.forEach { t ->
                FilterChip(selected = tab == t, onClick = { tab = t; error = null }, label = { Text(t.label) })
            }
        }
        when (tab) {
            SearchTab.Ytdlp -> {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it },
                        modifier = Modifier.weight(1f),
                        placeholder = { Text("Название, исполнитель, ссылка") },
                        singleLine = true,
                        shape = RoundedCornerShape(12.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    Button(
                        onClick = {
                            if (query.isNotBlank()) {
                                scope.launch {
                                    loading = true; error = null; results = emptyList()
                                    val res = PythonBridge.search(query.trim(), 15)
                                    loading = false
                                    if (res.ok) results = res.value.orEmpty() else error = res.error
                                }
                            }
                        },
                        enabled = !loading && query.isNotBlank(),
                    ) { Text("Найти") }
                }
                Text("Поиск YouTube / YouTube Music / SoundCloud / VK через yt-dlp", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp))
            }
            SearchTab.Link -> {
                OutlinedTextField(
                    value = link,
                    onValueChange = { link = it },
                    modifier = Modifier.fillMaxWidth(),
                    placeholder = { Text("Ссылка на трек, плейлист или альбом") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                )
                Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = {
                            if (link.isNotBlank()) {
                                scope.launch {
                                    loading = true; error = null; results = emptyList()
                                    val res = PythonBridge.playlistEntries(link.trim(), 100)
                                    loading = false
                                    if (res.ok) results = res.value.orEmpty() else error = res.error
                                }
                            }
                        },
                        enabled = !loading && link.isNotBlank(),
                    ) { Text("Показать треки") }
                    OutlinedButton(
                        onClick = {
                            if (link.isNotBlank()) {
                                scope.launch {
                                    loading = true; error = null; status = "Скачиваю по ссылке…"
                                    val quality = app.settings.current().quality
                                    val res = PythonBridge.download(link.trim(), app.repository.libraryDir.absolutePath, quality)
                                    val track = res.value
                                    if (res.ok && track != null) {
                                        app.repository.upsertTrack(track)
                                        app.repository.refreshLibraryFromDisk()
                                        status = "Скачано: ${track.displayTitle()}"
                                    } else {
                                        error = res.error ?: "Не удалось скачать"
                                        status = ""
                                    }
                                    loading = false
                                }
                            }
                        },
                        enabled = !loading && link.isNotBlank(),
                    ) { Text("Скачать") }
                }
                OutlinedButton(
                    onClick = { csvPicker.launch(arrayOf("text/*", "text/csv", "text/comma-separated-values", "*/*")) },
                    enabled = !loading,
                    modifier = Modifier.padding(top = 6.dp),
                ) { Text("Импорт библиотеки (CSV: Spotify / Я.Музыка / ВК / SC / YTM)") }
                Text(
                    "Строки без совпадения можно найти вручную во вкладке «yt-dlp». Spotify и Яндекс Музыка — только метаданные, аудио ищется матчингом (не оригинал).",
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
            SearchTab.Ai -> {
                OutlinedTextField(
                    value = aiQuery,
                    onValueChange = { aiQuery = it },
                    modifier = Modifier.fillMaxWidth(),
                    placeholder = { Text("Опишите, что хотите послушать") },
                    shape = RoundedCornerShape(12.dp),
                )
                Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = {
                            if (aiQuery.isNotBlank()) scope.launch {
                                loading = true; error = null; aiMatches = emptyList(); results = emptyList()
                                lastAiQuery = aiQuery.trim()
                                val settings = app.settings.current()
                                val config = AiConfig(settings.aiProvider, settings.aiBaseUrl, settings.aiModel, app.secure.aiApiKey)
                                val local = Search.filterAndSort(tracks, aiQuery.trim(), com.minispot.app.data.SortMode.Added, true).take(5)
                                val res = app.ai.searchLibrary(config, aiQuery.trim(), tracks)
                                loading = false
                                when (res) {
                                    is AiResult.Error -> {
                                        error = res.message
                                        if (local.isNotEmpty()) {
                                            aiMatches = local.map { track -> track to "Локальное совпадение" }
                                        }
                                    }
                                    is AiResult.Ok -> {
                                        val byId = tracks.associateBy { it.id }
                                        val matches = mutableListOf<Pair<Track, String>>()
                                        for (pair in res.value) {
                                            val track = byId[pair.first]
                                            if (track != null) matches.add(track to pair.second)
                                        }
                                        aiMatches = matches
                                        if (aiMatches.isEmpty()) status = "В библиотеке не нашлось — попробуйте поиск в интернете"
                                    }
                                }
                            }
                        },
                        enabled = !loading && aiQuery.isNotBlank(),
                    ) { Text("Найти в библиотеке") }
                    OutlinedButton(
                        onClick = {
                            val q = aiQuery.trim().ifBlank { lastAiQuery }
                            if (q.isNotBlank()) {
                                scope.launch {
                                    loading = true; error = null; results = emptyList()
                                    val res = PythonBridge.search(q, 15)
                                    loading = false
                                    if (res.ok) results = res.value.orEmpty() else error = res.error
                                }
                            }
                        },
                        enabled = !loading && (aiQuery.isNotBlank() || lastAiQuery.isNotBlank()),
                    ) { Text("Искать в интернете") }
                }
                if (app.secure.aiApiKey.isBlank() && settings.aiProvider != "ollama") {
                    Text(
                        "ИИ недоступен без API-ключа — настройте провайдера в «Настройках». Поиск в интернете через yt-dlp работает и без ИИ.",
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }
        if (loading) {
            Row(Modifier.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(8.dp))
                Text("Загрузка…", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        if (status.isNotBlank()) {
            Text(status, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(vertical = 4.dp))
        }
        error?.let {
            Text(it, color = MaterialTheme.colorScheme.error, fontSize = 13.sp, modifier = Modifier.padding(vertical = 4.dp))
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 12.dp)) {
            if (aiMatches.isNotEmpty()) {
                item {
                    Text("Кандидаты из библиотеки", fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(vertical = 6.dp))
                }
                items(aiMatches, key = { it.first.id }) { (track, reason) ->
                    Row(
                        Modifier.fillMaxWidth().padding(vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackCover(app.repository.coverFile(track)?.absolutePath, 44)
                        Spacer(Modifier.width(10.dp))
                        Column(Modifier.weight(1f)) {
                            Text(track.displayTitle(), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(track.displayArtist(), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (reason.isNotBlank()) Text(reason, fontSize = 11.sp, color = MaterialTheme.colorScheme.primary, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                        IconButton(onClick = { app.playback.playSingleTrack(track) }) { Icon(Icons.Default.PlayArrow, "Слушать") }
                    }
                }
            }
            if (results.isNotEmpty()) {
                item {
                    Text("Найдено: ${results.size}", fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(vertical = 6.dp))
                }
                items(results, key = { it.url }) { result ->
                    SearchResultCard(
                        result = result,
                        busy = busyUrl == result.url,
                        onPlay = { playResult(result) },
                        onDownload = { downloadResult(result, false) },
                        onEnqueue = { downloadResult(result, true) },
                    )
                }
            }
        }
    }
}

@Composable
fun SearchResultCard(
    result: SearchResult,
    busy: Boolean,
    onPlay: () -> Unit,
    onDownload: () -> Unit,
    onEnqueue: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 5.dp)
            .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(12.dp))
            .padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RemoteCover(result.thumbnail, 52)
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(result.title, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis, fontSize = 14.sp)
            Text(
                listOfNotNull(result.artist, formatDuration(result.duration).takeIf { it.isNotBlank() }).joinToString(" · "),
                fontSize = 12.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                TextButton(onClick = onPlay, enabled = !busy, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)) {
                    Icon(Icons.Default.PlayArrow, null, modifier = Modifier.size(16.dp))
                    Text("Слушать", fontSize = 12.sp)
                }
                TextButton(onClick = onDownload, enabled = !busy, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)) {
                    Icon(Icons.Default.Download, null, modifier = Modifier.size(16.dp))
                    Text("Скачать", fontSize = 12.sp)
                }
                TextButton(onClick = onEnqueue, enabled = !busy, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)) {
                    Icon(Icons.Default.QueueMusic, null, modifier = Modifier.size(16.dp))
                    Text("В очередь", fontSize = 12.sp)
                }
            }
        }
        if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
    }
}
