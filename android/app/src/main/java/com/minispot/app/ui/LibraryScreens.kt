package com.minispot.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.minispot.app.MinispotApp
import com.minispot.app.data.HistoryEntity
import com.minispot.app.data.PlaylistEntity
import com.minispot.app.data.Search
import com.minispot.app.data.SortMode
import com.minispot.app.data.Track
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

enum class LibraryTab(val label: String) { All("Все"), Favorites("Избранное"), History("История") }

@Composable
fun LibraryScreen(
    app: MinispotApp,
    tracks: List<Track>,
    playlists: List<PlaylistEntity>,
    likedIds: Set<String>,
    history: List<HistoryEntity>,
    currentId: String?,
    isPlaying: Boolean,
    onPlayList: (List<Track>, Int) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    var sort by remember { mutableStateOf(SortMode.Added) }
    var desc by remember { mutableStateOf(true) }
    var tab by remember { mutableStateOf(LibraryTab.All) }
    var pendingDelete by remember { mutableStateOf<Track?>(null) }
    var pickerFor by remember { mutableStateOf<Track?>(null) }

    val byId = remember(tracks) { tracks.associateBy { it.id } }
    val source = remember(tracks, tab, likedIds, history, byId) {
        when (tab) {
            LibraryTab.All -> tracks
            LibraryTab.Favorites -> tracks.filter { it.id in likedIds }
            LibraryTab.History -> history.mapNotNull { byId[it.trackId] }.distinctBy { it.id }
        }
    }
    val visible = remember(source, query, sort, desc) { Search.filterAndSort(source, query, sort, desc) }
    val cover = { t: Track -> app.repository.coverFile(t)?.absolutePath }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                modifier = Modifier.weight(1f),
                placeholder = { Text("Поиск по библиотеке") },
                leadingIcon = { Icon(Icons.Default.Search, null) },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
            )
        }
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            LibraryTab.entries.forEach { t ->
                FilterChip(selected = tab == t, onClick = { tab = t }, label = { Text(t.label, fontSize = 12.sp) })
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Button(
                onClick = {
                    if (visible.isNotEmpty()) {
                        val shuffled = visible.shuffled()
                        onPlayList(shuffled, 0)
                    }
                },
                enabled = visible.isNotEmpty(),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
            ) {
                Icon(Icons.Default.Shuffle, null, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(4.dp))
                Text("Перемешать", fontSize = 12.sp)
            }
            OutlinedButton(
                onClick = { if (visible.isNotEmpty()) onPlayList(visible, 0) },
                enabled = visible.isNotEmpty(),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
            ) {
                Icon(Icons.Default.PlayArrow, null, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(4.dp))
                Text("Играть", fontSize = 12.sp)
            }
            Spacer(Modifier.weight(1f))
            SortChip(sort, desc) { newSort ->
                if (newSort == sort) desc = !desc else { sort = newSort; desc = newSort == SortMode.Added }
            }
        }
        if (visible.isEmpty()) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(
                    if (tracks.isEmpty()) "Библиотека пуста — синхронизируйте Telegram или скачайте треки в «Поиске»"
                    else "Ничего не найдено",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(24.dp),
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
            ) {
                items(visible, key = { it.id }) { track ->
                    TrackRow(
                        track = track,
                        coverPath = cover(track),
                        isCurrent = track.id == currentId,
                        isPlaying = isPlaying && track.id == currentId,
                        isLiked = track.id in likedIds,
                        playlists = playlists,
                        onClick = {
                            val idx = visible.indexOf(track).coerceAtLeast(0)
                            onPlayList(visible, idx)
                        },
                        onEnqueue = { app.playback.enqueue(track) },
                        onPlayNext = { app.playback.playNext(track) },
                        onToggleLike = { scope.launch { app.repository.toggleLike(track.id) } },
                        onAddToPlaylist = { pid -> scope.launch { app.repository.addToPlaylist(pid, track.id) } },
                        onDelete = { pendingDelete = track },
                    )
                }
            }
        }
    }
    pendingDelete?.let { track ->
        ConfirmDialog(
            title = "Удалить трек?",
            text = "«${track.displayTitle()}» будет удалён из библиотеки и с устройства.",
            onConfirm = {
                scope.launch {
                    app.repository.deleteTrack(track)
                    app.repository.refreshLibraryFromDisk()
                }
            },
            onDismiss = { pendingDelete = null },
        )
    }
    pickerFor?.let { _ -> }
}

@Composable
private fun SortChip(current: SortMode, desc: Boolean, onPick: (SortMode) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { expanded = true }, contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)) {
            Text("${current.label} ${if (desc) "↓" else "↑"}", fontSize = 12.sp)
        }
        androidx.compose.material3.DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            SortMode.entries.forEach { mode ->
                androidx.compose.material3.DropdownMenuItem(
                    text = { Text(mode.label) },
                    onClick = { expanded = false; onPick(mode) },
                )
            }
        }
    }
}

@Composable
fun PlaylistsScreen(
    app: MinispotApp,
    playlists: List<PlaylistEntity>,
    onOpen: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var showCreate by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    var renameTarget by remember { mutableStateOf<PlaylistEntity?>(null) }
    var deleteTarget by remember { mutableStateOf<PlaylistEntity?>(null) }

    Column(Modifier.fillMaxSize().padding(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Плейлисты", fontSize = 20.sp, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
            Button(onClick = { showCreate = true }) {
                Icon(Icons.Default.Add, null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(4.dp))
                Text("Создать")
            }
        }
        Spacer(Modifier.height(8.dp))
        if (playlists.isEmpty()) {
            Text(
                "Плейлистов пока нет. Создайте первый и добавляйте треки через меню «⋮».",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        LazyColumn(Modifier.fillMaxSize()) {
            items(playlists, key = { it.id }) { playlist ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable { onOpen(playlist.id) }
                        .padding(vertical = 10.dp, horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(playlist.name, fontWeight = FontWeight.Medium)
                        Text("Плейлист", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    IconButton(onClick = { renameTarget = playlist; name = playlist.name }) {
                        Icon(Icons.Default.Edit, "Переименовать")
                    }
                    IconButton(onClick = { deleteTarget = playlist }) {
                        Icon(Icons.Default.Delete, "Удалить", tint = MaterialTheme.colorScheme.error)
                    }
                }
            }
        }
    }
    if (showCreate) {
        NameDialog(
            title = "Новый плейлист",
            initial = name,
            onConfirm = { newName ->
                scope.launch { app.repository.createPlaylist(newName) }
                showCreate = false
            },
            onDismiss = { showCreate = false },
        )
    }
    renameTarget?.let { target ->
        NameDialog(
            title = "Переименовать плейлист",
            initial = target.name,
            onConfirm = { newName ->
                scope.launch { app.repository.renamePlaylist(target.id, newName) }
                renameTarget = null
            },
            onDismiss = { renameTarget = null },
        )
    }
    deleteTarget?.let { target ->
        ConfirmDialog(
            title = "Удалить плейлист?",
            text = "Плейлист «${target.name}» будет удалён. Треки останутся в библиотеке.",
            onConfirm = { scope.launch { app.repository.deletePlaylist(target.id) } },
            onDismiss = { deleteTarget = null },
        )
    }
}

@Composable
private fun NameDialog(title: String, initial: String, onConfirm: (String) -> Unit, onDismiss: () -> Unit) {
    var value by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            OutlinedTextField(
                value = value,
                onValueChange = { value = it },
                singleLine = true,
                placeholder = { Text("Название") },
            )
        },
        confirmButton = {
            TextButton(onClick = { if (value.isNotBlank()) onConfirm(value.trim()) }) { Text("Сохранить") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Отмена") } },
    )
}

@Composable
fun PlaylistDetailScreen(
    app: MinispotApp,
    playlist: PlaylistEntity,
    tracks: List<Track>,
    likedIds: Set<String>,
    playlists: List<PlaylistEntity>,
    currentId: String?,
    isPlaying: Boolean,
    onBack: () -> Unit,
    onPlayList: (List<Track>, Int) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var draggingId by remember { mutableStateOf<String?>(null) }
    var dragOffset by remember { mutableStateOf(0f) }
    var dragTargetIndex by remember { mutableStateOf(-1) }
    val rowHeightPx = with(androidx.compose.ui.platform.LocalDensity.current) { 68.dp.toPx() }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onBack) { Icon(Icons.Default.ArrowBack, "Назад") }
            Text(playlist.name, fontWeight = FontWeight.Bold, fontSize = 18.sp, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            IconButton(
                onClick = { if (tracks.isNotEmpty()) onPlayList(tracks.shuffled(), 0) },
                enabled = tracks.isNotEmpty(),
            ) { Icon(Icons.Default.Shuffle, "Перемешать") }
            IconButton(
                onClick = { if (tracks.isNotEmpty()) onPlayList(tracks, 0) },
                enabled = tracks.isNotEmpty(),
            ) { Icon(Icons.Default.PlayArrow, "Играть") }
        }
        if (tracks.isEmpty()) {
            Text(
                "В плейлисте пока нет треков. Добавьте их из библиотеки через меню «⋮».",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(16.dp),
            )
        }
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
            tracks.forEachIndexed { index, track ->
                val isDragging = draggingId == track.id
                val targetIndex = if (isDragging) dragTargetIndex else -1
                val background = when {
                    isDragging -> MaterialTheme.colorScheme.surfaceVariant
                    targetIndex == index -> MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.6f)
                    else -> Color.Transparent
                }
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(64.dp)
                        .background(background, RoundedCornerShape(10.dp)),
                ) {
                    TrackRow(
                        track = track,
                        coverPath = app.repository.coverFile(track)?.absolutePath,
                        isCurrent = track.id == currentId,
                        isPlaying = isPlaying && track.id == currentId,
                        isLiked = track.id in likedIds,
                        playlists = playlists,
                        onClick = { onPlayList(tracks, index) },
                        onEnqueue = { app.playback.enqueue(track) },
                        onPlayNext = { app.playback.playNext(track) },
                        onToggleLike = { scope.launch { app.repository.toggleLike(track.id) } },
                        onAddToPlaylist = { pid -> scope.launch { app.repository.addToPlaylist(pid, track.id) } },
                        onDelete = { scope.launch { app.repository.removeFromPlaylist(playlist.id, track.id) } },
                        trailing = {
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                IconButton(
                                    onClick = {
                                        if (index > 0) {
                                            val ids = tracks.map { it.id }.toMutableList()
                                            val moved = ids.removeAt(index)
                                            ids.add(index - 1, moved)
                                            scope.launch { app.repository.reorderPlaylist(playlist.id, ids) }
                                        }
                                    },
                                    enabled = index > 0,
                                    modifier = Modifier.size(26.dp),
                                ) { Icon(Icons.Default.KeyboardArrowUp, "Выше", modifier = Modifier.size(16.dp)) }
                                IconButton(
                                    onClick = {
                                        if (index < tracks.lastIndex) {
                                            val ids = tracks.map { it.id }.toMutableList()
                                            val moved = ids.removeAt(index)
                                            ids.add(index + 1, moved)
                                            scope.launch { app.repository.reorderPlaylist(playlist.id, ids) }
                                        }
                                    },
                                    enabled = index < tracks.lastIndex,
                                    modifier = Modifier.size(26.dp),
                                ) { Icon(Icons.Default.KeyboardArrowDown, "Ниже", modifier = Modifier.size(16.dp)) }
                            }
                        },
                    )
                    // Drag handle: drag vertically to reorder; up/down buttons remain for accessibility.
                    Box(
                        Modifier
                            .align(Alignment.CenterStart)
                            .size(22.dp)
                            .pointerInput(tracks.map { it.id }) {
                                detectDragGestures(
                                    onDragStart = {
                                        draggingId = track.id
                                        dragOffset = 0f
                                        dragTargetIndex = index
                                    },
                                    onDragEnd = {
                                        val target = dragTargetIndex
                                        draggingId = null
                                        dragTargetIndex = -1
                                        dragOffset = 0f
                                        if (target >= 0 && target != index) {
                                            val ids = tracks.map { it.id }.toMutableList()
                                            val moved = ids.removeAt(index)
                                            ids.add(target.coerceIn(0, ids.size), moved)
                                            scope.launch { app.repository.reorderPlaylist(playlist.id, ids) }
                                        }
                                    },
                                    onDragCancel = {
                                        draggingId = null
                                        dragTargetIndex = -1
                                        dragOffset = 0f
                                    },
                                    onDrag = { change, dragAmount ->
                                        change.consume()
                                        dragOffset += dragAmount.y
                                        val delta = (dragOffset / rowHeightPx).roundToInt()
                                        dragTargetIndex = (index + delta).coerceIn(0, tracks.lastIndex)
                                    },
                                )
                            },
                    )
                }
            }
        }
    }
}
