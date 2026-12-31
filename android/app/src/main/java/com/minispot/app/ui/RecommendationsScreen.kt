package com.minispot.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.minispot.app.MinispotApp
import com.minispot.app.bridge.PythonBridge
import com.minispot.app.data.RecCandidate
import com.minispot.app.data.SearchResult
import com.minispot.app.data.Shelf
import com.minispot.app.data.Track
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

@Composable
fun RecommendationsScreen(app: MinispotApp, tracks: List<Track>) {
    val scope = rememberCoroutineScope()
    var shelves by remember { mutableStateOf<List<Shelf>>(emptyList()) }
    var loading by remember { mutableStateOf(false) }
    var note by remember { mutableStateOf<String?>(null) }
    var progress by remember { mutableStateOf("") }
    var job by remember { mutableStateOf<Job?>(null) }
    var busyUrl by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf("") }
    val byId = remember(tracks) { tracks.associateBy { it.id } }

    suspend fun loadLocal() {
        val local = app.repository.localShelvesNow()
        val (cached, _) = app.repository.loadCachedShelves()
        val merged = (cached + local).distinctBy { it.title }
        shelves = if (merged.isEmpty()) local else merged
    }

    LaunchedEffect(Unit) {
        loadLocal()
        val (cached, generatedAt) = app.repository.loadCachedShelves()
        val settings = app.settings.current()
        val ttl = settings.recsRefreshHours.coerceIn(1, 24) * 3600L
        if (cached.isEmpty() || System.currentTimeMillis() / 1000 - generatedAt > ttl) {
            if (settings.externalRecs) {
                loading = true
                progress = "Обновляю рекомендации…"
                val current = tracks.firstOrNull { it.id == app.playback.state.value.current?.track?.id }
                val (result, error) = app.repository.refreshRecommendations(settings, current)
                shelves = result
                note = error?.let { "Офлайн-режим: внешние рекомендации недоступны ($it)" }
                loading = false
                progress = ""
            } else {
                note = "Онлайн-рекомендации отключены в настройках"
            }
        }
    }

    fun refresh() {
        if (loading) return
        job = scope.launch {
            loading = true
            note = null
            progress = "Ищу: подбираю запросы…"
            val settings = app.settings.current()
            if (!settings.externalRecs) {
                shelves = app.repository.localShelvesNow()
                loading = false
                progress = ""
                note = "Онлайн-рекомендации отключены в настройках"
                return@launch
            }
            val current = tracks.firstOrNull { it.id == app.playback.state.value.current?.track?.id }
            val (result, error) = app.repository.refreshRecommendations(settings, current)
            if (error != null) note = "Офлайн-режим: ${error}"
            shelves = result
            loading = false
            progress = ""
        }
    }

    fun playCandidate(c: RecCandidate) {
        val result = SearchResult(c.title, c.artist, c.url, c.duration, c.thumbnail)
        scope.launch {
            busyUrl = c.url
            status = "Получаю поток…"
            val res = PythonBridge.streamUrl(c.url)
            busyUrl = null
            status = ""
            val info = res.value
            if (res.ok && info != null && info.url.isNotBlank()) {
                app.playback.playStream(result, info)
            } else {
                note = res.error ?: "Не удалось открыть поток"
            }
        }
    }

    fun downloadCandidate(c: RecCandidate) {
        val result = SearchResult(c.title, c.artist, c.url, c.duration, c.thumbnail)
        scope.launch {
            busyUrl = c.url
            status = "Скачиваю «${c.title}»…"
            val res = PythonBridge.download(result.url, app.repository.libraryDir.absolutePath, app.settings.current().quality)
            val track = res.value
            if (res.ok && track != null) {
                app.repository.upsertTrack(track)
                app.repository.refreshLibraryFromDisk()
                status = "Скачано: ${track.displayTitle()}"
            } else {
                note = res.error ?: "Не удалось скачать"
                status = ""
            }
            busyUrl = null
        }
    }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("Рекомендации", fontSize = 20.sp, fontWeight = FontWeight.Bold)
                Text("На основе истории, лайков, плейлистов и ИИ-тегов", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (loading) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(6.dp))
                TextButton(onClick = { job?.cancel(); loading = false; progress = ""; note = "Обновление отменено" }) {
                    Text("Отмена", fontSize = 12.sp)
                }
            } else {
                OutlinedButton(onClick = { refresh() }, contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)) {
                    Icon(Icons.Default.Refresh, null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("Обновить", fontSize = 12.sp)
                }
            }
        }
        if (progress.isNotBlank()) {
            Text(progress, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 12.dp))
        }
        note?.let {
            Text(
                it,
                fontSize = 12.sp,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
            )
        }
        if (status.isNotBlank()) {
            Text(status, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 12.dp))
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 12.dp, start = 12.dp, end = 12.dp)) {
            if (shelves.isEmpty() && !loading) {
                item {
                    Text(
                        "Пока нет рекомендаций. Послушайте несколько треков, поставьте лайки или добавьте плейлисты — полки появятся здесь.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(vertical = 16.dp),
                    )
                }
            }
            items(shelves, key = { it.title }) { shelf ->
                Column(Modifier.padding(bottom = 12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(shelf.title, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, modifier = Modifier.weight(1f))
                        if (shelf.offline) {
                            Text("офлайн-кэш", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    Spacer(Modifier.size(4.dp))
                    val localTracks = shelf.trackIds.mapNotNull { byId[it] }
                    localTracks.forEach { track ->
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .clickable { app.playback.playTrackList(localTracks, localTracks.indexOf(track)) }
                                .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(10.dp))
                                .padding(vertical = 6.dp, horizontal = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TrackCover(app.repository.coverFile(track)?.absolutePath, 44)
                            Spacer(Modifier.width(10.dp))
                            Column(Modifier.weight(1f)) {
                                Text(track.displayTitle(), maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 14.sp)
                                Text(track.displayArtist(), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            if (track.duration > 0) {
                                Text(formatDuration(track.duration), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                    shelf.candidates.forEach { candidate ->
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .clickable { playCandidate(candidate) }
                                .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(10.dp))
                                .padding(vertical = 6.dp, horizontal = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RemoteCover(candidate.thumbnail, 44)
                            Spacer(Modifier.width(10.dp))
                            Column(Modifier.weight(1f)) {
                                Text(candidate.title, maxLines = 2, overflow = TextOverflow.Ellipsis, fontSize = 14.sp)
                                Text(
                                    listOfNotNull(
                                        candidate.artist,
                                        formatDuration(candidate.duration).takeIf { it.isNotBlank() },
                                        "score %.2f".format(candidate.score),
                                    ).joinToString(" · "),
                                    fontSize = 11.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            if (busyUrl == candidate.url) {
                                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            } else {
                                IconButton(onClick = { downloadCandidate(candidate) }) {
                                    Icon(Icons.Default.Download, "Скачать", modifier = Modifier.size(20.dp))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
