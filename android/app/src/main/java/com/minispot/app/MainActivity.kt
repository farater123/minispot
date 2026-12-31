package com.minispot.app

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.PlaylistPlay
import androidx.compose.material.icons.filled.Explore
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import com.minispot.app.data.AppSettings
import com.minispot.app.data.toModel
import com.minispot.app.ui.FullPlayer
import com.minispot.app.ui.LibraryScreen
import com.minispot.app.ui.MiniPlayer
import com.minispot.app.ui.MinispotTheme
import com.minispot.app.ui.PlaylistDetailScreen
import com.minispot.app.ui.PlaylistsScreen
import com.minispot.app.ui.RecommendationsScreen
import com.minispot.app.ui.SearchScreen
import com.minispot.app.ui.SettingsScreen
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val notificationPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        setContent {
            val app = MinispotApp.instance
            val settings by app.settings.flow.collectAsState(initial = AppSettings())
            MinispotTheme(settings.theme, settings.accent) {
                MinispotRoot(app, settings)
            }
        }
    }
}

private enum class Tab(val label: String, val icon: ImageVector) {
    Library("Библиотека", Icons.Default.LibraryMusic),
    Search("Поиск", Icons.Default.Search),
    Recs("Рекомендации", Icons.Default.Explore),
    Playlists("Плейлисты", Icons.Default.PlaylistPlay),
    Settings("Настройки", Icons.Default.Settings),
}

@Composable
private fun MinispotRoot(app: MinispotApp, settings: AppSettings) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val trackEntities by app.repository.tracksFlow.collectAsState(initial = emptyList())
    val tracks = remember(trackEntities) { trackEntities.map { it.toModel() } }
    val playlists by app.repository.playlistsFlow.collectAsState(initial = emptyList())
    val likes by app.repository.likesFlow.collectAsState(initial = emptyList())
    val likedIds = remember(likes) { likes.map { it.trackId }.toSet() }
    val history by app.repository.historyFlow.collectAsState(initial = emptyList())
    val playlistEntries by app.repository.playlistTracksFlow.collectAsState(initial = emptyList())
    val playback by app.playback.state.collectAsState()

    var tab by remember { mutableStateOf(Tab.Library) }
    var openPlaylistId by remember { mutableStateOf<String?>(null) }
    var fullPlayer by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        scope.launch { app.repository.refreshLibraryFromDisk() }
    }

    Scaffold(
        bottomBar = {
            Column {
                MiniPlayer(
                    state = playback,
                    onExpand = { fullPlayer = true },
                    onToggle = { app.playback.togglePlayPause() },
                    onNext = { app.playback.next() },
                    onPrevious = { app.playback.previous() },
                )
                NavigationBar {
                    Tab.entries.forEach { t ->
                        NavigationBarItem(
                            selected = tab == t,
                            onClick = { tab = t; openPlaylistId = null },
                            icon = { Icon(t.icon, t.label) },
                            label = { Text(t.label, maxLines = 1) },
                        )
                    }
                }
            }
        },
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding)) {
            when (tab) {
                Tab.Library -> LibraryScreen(
                    app = app,
                    tracks = tracks,
                    playlists = playlists,
                    likedIds = likedIds,
                    history = history,
                    currentId = playback.current?.track?.id,
                    isPlaying = playback.isPlaying,
                    onPlayList = { list, idx -> app.playback.playTrackList(list, idx) },
                )
                Tab.Search -> SearchScreen(app, tracks, settings)
                Tab.Recs -> RecommendationsScreen(app, tracks)
                Tab.Playlists -> {
                    val pid = openPlaylistId
                    val playlist = playlists.firstOrNull { it.id == pid }
                    if (playlist != null) {
                        val byId = remember(tracks) { tracks.associateBy { it.id } }
                        val items = remember(playlistEntries, playlist.id, byId) {
                            playlistEntries.filter { it.playlistId == playlist.id }.mapNotNull { byId[it.trackId] }
                        }
                        PlaylistDetailScreen(
                            app = app,
                            playlist = playlist,
                            tracks = items,
                            likedIds = likedIds,
                            playlists = playlists,
                            currentId = playback.current?.track?.id,
                            isPlaying = playback.isPlaying,
                            onBack = { openPlaylistId = null },
                            onPlayList = { list, idx -> app.playback.playTrackList(list, idx) },
                        )
                    } else {
                        PlaylistsScreen(app, playlists, onOpen = { openPlaylistId = it })
                    }
                }
                Tab.Settings -> SettingsScreen(app, settings)
            }
            if (fullPlayer && playback.current != null) {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    FullPlayer(
                        state = playback,
                        onClose = { fullPlayer = false },
                        onToggle = { app.playback.togglePlayPause() },
                        onNext = { app.playback.next() },
                        onPrevious = { app.playback.previous() },
                        onSeek = { app.playback.seekToFraction(it) },
                        onSeekBy = { app.playback.seekTo((playback.positionMs + it).coerceAtLeast(0)) },
                        onToggleShuffle = { app.playback.toggleShuffle() },
                        onCycleRepeat = { app.playback.cycleRepeat() },
                    )
                }
            }
        }
    }

    playback.error?.let { err ->
        AlertDialog(
            onDismissRequest = { app.playback.clearError() },
            title = { Text("Ошибка воспроизведения") },
            text = { Text(err) },
            confirmButton = { TextButton(onClick = { app.playback.clearError() }) { Text("OK") } },
        )
    }

    if (!settings.disclaimerAccepted) {
        AlertDialog(
            onDismissRequest = { },
            title = { Text("Добро пожаловать в minispot") },
            text = {
                Text(
                    "Приложение не содержит музыки. Оно работает с вашей локальной библиотекой, вашим Telegram-аккаунтом и публичными источниками через yt-dlp. " +
                        "Скачивание и стрим контента — на ваш риск и в соответствии с законами вашей страны. " +
                        "Данные хранятся только на устройстве, телеметрии нет. Ключи ИИ — в защищённом хранилище Android.",
                )
            },
            confirmButton = {
                TextButton(onClick = { scope.launch { app.settings.update { it.copy(disclaimerAccepted = true) } } }) {
                    Text("Понятно")
                }
            },
        )
    }
    @Suppress("UNUSED_EXPRESSION")
    context
}
