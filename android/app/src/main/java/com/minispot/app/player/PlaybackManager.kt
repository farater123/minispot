package com.minispot.app.player

import android.app.PendingIntent
import android.content.Intent
import android.net.Uri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import com.minispot.app.MinispotApp
import com.minispot.app.MainActivity
import com.minispot.app.bridge.PythonBridge
import com.minispot.app.data.SearchResult
import com.minispot.app.data.StreamInfo
import com.minispot.app.data.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import java.io.File

data class QueueItem(
    val key: String,
    val title: String,
    val artist: String,
    val track: Track? = null,
    val streamUrl: String? = null,
    val artworkUri: String? = null,
    val duration: Int = 0,
)

data class PlaybackState(
    val current: QueueItem? = null,
    val isPlaying: Boolean = false,
    val buffering: Boolean = false,
    val positionMs: Long = 0,
    val durationMs: Long = 0,
    val shuffle: Boolean = false,
    val repeatMode: Int = Player.REPEAT_MODE_OFF,
    val queueSize: Int = 0,
    val queueIndex: Int = 0,
    val error: String? = null,
)

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class PlaybackManager(private val app: MinispotApp) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val http = OkHttpClient.Builder().build()
    private val databaseProvider = StandaloneDatabaseProvider(app)
    private val cache: SimpleCache = SimpleCache(
        File(app.cacheDir, "streams"),
        LeastRecentlyUsedCacheEvictor(512L * 1024 * 1024),
        databaseProvider,
    )

    val player: ExoPlayer = ExoPlayer.Builder(app)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(C.USAGE_MEDIA)
                .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                .build(),
            true,
        )
        .setHandleAudioBecomingNoisy(true)
        .build()

    val session: MediaSession = MediaSession.Builder(app, player)
        .setSessionActivity(
            PendingIntent.getActivity(
                app,
                0,
                Intent(app, MainActivity::class.java),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            ),
        )
        .build()

    private val _state = MutableStateFlow(PlaybackState())
    val state: StateFlow<PlaybackState> = _state.asStateFlow()

    private val items = mutableListOf<QueueItem>()
    private var lastPositionSave = 0L

    init {
        player.addListener(object : Player.Listener {
            override fun onPlaybackStateChanged(playbackState: Int) {
                emit()
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (!isPlaying) persistPosition()
                emit()
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                emit()
                val item = currentItem()
                if (item?.track != null && reason == 1) {
                    scope.launch(Dispatchers.IO) { app.repository.recordPlay(item.track.id) }
                }
            }

            override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) = emit()
            override fun onRepeatModeChanged(repeatMode: Int) = emit()
            override fun onPlayerError(error: PlaybackException) {
                _state.value = _state.value.copy(error = humanPlaybackError(error), buffering = false)
                // Retry once for expired signed URLs.
                val item = currentItem()
                if (item?.streamUrl != null) {
                    scope.launch {
                        val res = PythonBridge.streamUrl(item.streamUrl)
                        if (res.ok && res.value != null) {
                            val oldIndex = player.currentMediaItemIndex
                            val media = buildStreamItem(item.copy(streamUrl = res.value!!.url), res.value!!)
                            player.removeMediaItem(oldIndex)
                            player.addMediaItem(oldIndex, media)
                            player.seekTo(oldIndex, 0)
                            player.prepare()
                            player.play()
                        }
                    }
                }
            }
        })
        scope.launch {
            while (true) {
                kotlinx.coroutines.delay(500)
                if (player.isPlaying) {
                    _state.value = _state.value.copy(positionMs = player.currentPosition, durationMs = player.duration.coerceAtLeast(0))
                    if (System.currentTimeMillis() - lastPositionSave > 5000) persistPosition()
                }
            }
        }
    }

    private fun persistPosition() {
        lastPositionSave = System.currentTimeMillis()
        val item = currentItem() ?: return
        val track = item.track ?: return
        val pos = player.currentPosition
        scope.launch(Dispatchers.IO) { app.repository.savePosition(track.id, pos) }
    }

    private fun humanPlaybackError(error: PlaybackException): String = when (error.errorCode) {
        PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
        PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
        -> "Нет соединения с интернетом"
        PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS -> "Поток недоступен (возможно, ссылка устарела)"
        PlaybackException.ERROR_CODE_DECODING_FAILED,
        PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
        -> "Не удалось декодировать файл"
        else -> "Ошибка воспроизведения"
    }

    private fun currentItem(): QueueItem? {
        val idx = player.currentMediaItemIndex
        return items.getOrNull(idx) ?: items.firstOrNull()
    }

    private fun emit() {
        val item = currentItem()
        _state.value = _state.value.copy(
            current = item,
            isPlaying = player.isPlaying,
            buffering = player.playbackState == Player.STATE_BUFFERING,
            positionMs = player.currentPosition.coerceAtLeast(0),
            durationMs = player.duration.takeIf { it > 0 } ?: (item?.duration?.times(1000L) ?: 0L),
            shuffle = player.shuffleModeEnabled,
            repeatMode = player.repeatMode,
            queueSize = player.mediaItemCount,
            queueIndex = player.currentMediaItemIndex,
            error = null,
        )
    }

    private fun localItem(track: Track): QueueItem = QueueItem(
        key = track.id,
        title = track.displayTitle(),
        artist = track.displayArtist(),
        track = track,
        artworkUri = app.repository.coverFile(track)?.let { Uri.fromFile(it).toString() },
        duration = track.duration,
    )

    private fun mediaItem(item: QueueItem, uri: String, headers: Map<String, String>): MediaItem {
        val metadata = MediaMetadata.Builder()
            .setTitle(item.title)
            .setArtist(item.artist)
            .setArtworkUri(item.artworkUri?.let { Uri.parse(it) })
            .build()
        val builder = MediaItem.Builder().setMediaId(item.key).setUri(uri).setMediaMetadata(metadata)
        if (headers.isNotEmpty()) builder.setRequestMetadata(androidx.media3.common.MediaItem.RequestMetadata.Builder().build())
        return builder.build()
    }

    private fun buildStreamItem(item: QueueItem, info: StreamInfo): MediaItem {
        val upstream = OkHttpDataSource.Factory(http)
            .setDefaultRequestProperties(info.headers + mapOf("User-Agent" to (info.headers["User-Agent"] ?: "Mozilla/5.0")))
        val cacheFactory = CacheDataSource.Factory()
            .setCache(cache)
            .setUpstreamDataSourceFactory(upstream)
            .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)
        val source = DefaultMediaSourceFactory(cacheFactory).createMediaSource(mediaItem(item, info.url, info.headers))
        player.setMediaSource(source)
        return mediaItem(item, info.url, info.headers)
    }

    fun playTrackList(tracks: List<Track>, startIndex: Int) {
        if (tracks.isEmpty()) return
        items.clear()
        items.addAll(tracks.map { localItem(it) })
        player.setMediaItems(items.mapIndexed { i, item ->
            val file = app.repository.trackFile(item.track!!)
            mediaItem(item, Uri.fromFile(file).toString(), emptyMap())
        }, startIndex.coerceIn(0, tracks.lastIndex), 0)
        player.prepare()
        player.play()
        val track = tracks[startIndex.coerceIn(0, tracks.lastIndex)]
        scope.launch(Dispatchers.IO) {
            app.repository.recordPlay(track.id)
            val saved = app.repository.savedPosition(track.id)
            if (saved > 5000) {
                withContextMain { player.seekTo(saved) }
            }
        }
        emit()
    }

    private suspend fun withContextMain(block: () -> Unit) = kotlinx.coroutines.withContext(Dispatchers.Main) { block() }

    fun playSingleTrack(track: Track) = playTrackList(listOf(track), 0)

    fun playStream(result: SearchResult, info: StreamInfo) {
        val item = QueueItem(
            key = result.url,
            title = info.title.ifBlank { result.title },
            artist = info.artist.ifBlank { result.artist },
            streamUrl = result.url,
            artworkUri = info.thumbnail ?: result.thumbnail,
            duration = info.duration.takeIf { it > 0 } ?: result.duration,
        )
        items.clear()
        items.add(item)
        val upstream = OkHttpDataSource.Factory(http)
            .setDefaultRequestProperties(info.headers + mapOf("User-Agent" to (info.headers["User-Agent"] ?: "Mozilla/5.0")))
        val cacheFactory = CacheDataSource.Factory()
            .setCache(cache)
            .setUpstreamDataSourceFactory(upstream)
            .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)
        player.setMediaSource(DefaultMediaSourceFactory(cacheFactory).createMediaSource(mediaItem(item, info.url, info.headers)))
        player.prepare()
        player.play()
        emit()
    }

    fun enqueue(track: Track) {
        val item = localItem(track)
        items.add(item)
        player.addMediaItem(mediaItem(item, Uri.fromFile(app.repository.trackFile(track)).toString(), emptyMap()))
        emit()
    }

    fun playNext(track: Track) {
        val item = localItem(track)
        val insertAt = (player.currentMediaItemIndex + 1).coerceIn(0, items.size)
        items.add(insertAt, item)
        player.addMediaItem(insertAt, mediaItem(item, Uri.fromFile(app.repository.trackFile(track)).toString(), emptyMap()))
        emit()
    }

    fun togglePlayPause() {
        if (player.isPlaying) player.pause() else {
            if (player.playbackState == Player.STATE_IDLE) player.prepare()
            player.play()
        }
        emit()
    }

    fun next() {
        if (player.hasNextMediaItem()) player.seekToNextMediaItem()
        emit()
    }

    fun previous() {
        if (player.currentPosition > 3000) player.seekTo(0) else if (player.hasPreviousMediaItem()) player.seekToPreviousMediaItem()
        emit()
    }

    fun seekTo(ms: Long) {
        player.seekTo(ms.coerceAtLeast(0))
        _state.value = _state.value.copy(positionMs = ms.coerceAtLeast(0))
    }

    fun seekToFraction(fraction: Float) {
        val dur = player.duration.takeIf { it > 0 } ?: return
        seekTo((dur * fraction.coerceIn(0f, 1f)).toLong())
    }

    fun toggleShuffle() {
        player.shuffleModeEnabled = !player.shuffleModeEnabled
        emit()
    }

    fun cycleRepeat() {
        player.repeatMode = when (player.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
        emit()
    }

    fun clearError() {
        _state.value = _state.value.copy(error = null)
    }

    fun release() {
        persistPosition()
        session.release()
        player.release()
        runCatching { cache.release() }
        scope.cancel()
    }
}
