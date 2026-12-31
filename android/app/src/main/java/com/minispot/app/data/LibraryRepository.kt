package com.minispot.app.data

import android.content.Context
import com.minispot.app.ai.AiClient
import com.minispot.app.ai.AiConfig
import com.minispot.app.ai.AiResult
import com.minispot.app.bridge.PythonBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.File
import java.util.UUID

class LibraryRepository(private val context: Context, private val db: AppDatabase) {
    private val dao = db.libraryDao()
    private val json = Json { ignoreUnknownKeys = true; prettyPrint = true; encodeDefaults = true }

    val libraryDir: File get() = File(context.filesDir, "library").apply { mkdirs() }
    val audioDir: File get() = File(libraryDir, "audio").apply { mkdirs() }
    val coversDir: File get() = File(libraryDir, "covers").apply { mkdirs() }
    val tgDir: File get() = File(context.filesDir, "tg").apply { mkdirs() }
    val pylibDir: File get() = File(context.filesDir, "pylib").apply { mkdirs() }
    val cacheDir: File get() = File(context.cacheDir, "streams").apply { mkdirs() }
    private val recsCacheFile: File get() = File(libraryDir, "cache/recs.json")

    val tracksFlow: Flow<List<TrackEntity>> = dao.tracksFlow()
    val playlistsFlow: Flow<List<PlaylistEntity>> = dao.playlistsFlow()
    val likesFlow: Flow<List<LikeEntity>> = dao.likesFlow()
    val historyFlow: Flow<List<HistoryEntity>> = dao.historyFlow()
    val playlistTracksFlow: Flow<List<PlaylistTrackEntity>> = dao.allPlaylistTracksFlow()

    fun trackFile(track: Track): File {
        val f = File(track.path)
        return if (f.isAbsolute) f else File(libraryDir, track.path)
    }

    fun coverFile(track: Track): File? {
        val p = track.coverPath ?: return null
        val f = File(p)
        val resolved = if (f.isAbsolute) f else File(libraryDir, p)
        return resolved.takeIf { it.exists() }
    }

    suspend fun refreshLibraryFromDisk(): Int = withContext(Dispatchers.IO) {
        val indexFile = File(libraryDir, "index.json")
        if (!indexFile.exists()) return@withContext 0
        val parsed = runCatching {
            json.decodeFromString<List<Track>>(indexFile.readText())
        }.getOrDefault(emptyList())
        val existing = parsed.filter { trackFile(it).exists() }
        dao.upsertTracks(existing.map { it.toEntity() })
        if (existing.isNotEmpty()) {
            dao.deleteTracksNotIn(existing.map { it.id })
        } else {
            dao.upsertTracks(emptyList())
        }
        existing.size
    }

    suspend fun upsertTrack(track: Track) = withContext(Dispatchers.IO) {
        dao.upsertTrack(track.toEntity())
        mergeIntoIndex(listOf(track))
    }

    private fun mergeIntoIndex(newTracks: List<Track>) {
        val indexFile = File(libraryDir, "index.json")
        val existing = runCatching {
            if (indexFile.exists()) json.decodeFromString<List<Track>>(indexFile.readText()) else emptyList()
        }.getOrDefault(emptyList())
        val byId = existing.associateBy { it.id }.toMutableMap()
        newTracks.forEach { byId[it.id] = it }
        val merged = byId.values.sortedByDescending { it.addedAt }
        runCatching {
            indexFile.parentFile?.mkdirs()
            val tmp = File(indexFile.parentFile, "index.json.tmp")
            tmp.writeText(json.encodeToString(merged))
            tmp.renameTo(indexFile)
        }
    }

    suspend fun deleteTrack(track: Track) = withContext(Dispatchers.IO) {
        runCatching { trackFile(track).delete() }
        dao.deleteTrack(track.id)
        val indexFile = File(libraryDir, "index.json")
        val existing = runCatching {
            if (indexFile.exists()) json.decodeFromString<List<Track>>(indexFile.readText()) else emptyList()
        }.getOrDefault(emptyList()).filter { it.id != track.id }
        runCatching { indexFile.writeText(json.encodeToString(existing)) }
    }

    // ----- playlists -----

    suspend fun createPlaylist(name: String): PlaylistEntity = withContext(Dispatchers.IO) {
        val entity = PlaylistEntity(UUID.randomUUID().toString().take(8), name.trim(), System.currentTimeMillis() / 1000)
        dao.upsertPlaylist(entity)
        entity
    }

    suspend fun renamePlaylist(id: String, name: String) = withContext(Dispatchers.IO) {
        dao.playlist(id)?.let { dao.upsertPlaylist(it.copy(name = name.trim())) }
    }

    suspend fun deletePlaylist(id: String) = withContext(Dispatchers.IO) {
        dao.clearPlaylistTracks(id)
        dao.deletePlaylist(id)
    }

    suspend fun addToPlaylist(playlistId: String, trackId: String): Boolean = withContext(Dispatchers.IO) {
        val current = dao.playlistTracks(playlistId)
        if (current.any { it.trackId == trackId }) return@withContext false
        val pos = dao.maxPlaylistPosition(playlistId) + 1
        dao.upsertPlaylistTrack(PlaylistTrackEntity(playlistId, trackId, pos))
        true
    }

    suspend fun removeFromPlaylist(playlistId: String, trackId: String) = withContext(Dispatchers.IO) {
        dao.removeFromPlaylist(playlistId, trackId)
        dao.reorderPlaylist(playlistId, dao.playlistTracks(playlistId).map { it.trackId })
    }

    suspend fun reorderPlaylist(playlistId: String, orderedIds: List<String>) = withContext(Dispatchers.IO) {
        dao.reorderPlaylist(playlistId, orderedIds)
    }

    suspend fun playlistTracks(playlistId: String): List<Track> = withContext(Dispatchers.IO) {
        val all = dao.allTracks().associateBy { it.id }
        dao.playlistTracks(playlistId).mapNotNull { all[it.trackId]?.toModel() }
    }

    // ----- likes / history / tags -----

    suspend fun toggleLike(trackId: String): Boolean = withContext(Dispatchers.IO) {
        if (dao.isLiked(trackId)) {
            dao.unlike(trackId); false
        } else {
            dao.like(LikeEntity(trackId, System.currentTimeMillis() / 1000)); true
        }
    }

    suspend fun recordPlay(trackId: String, skipped: Boolean = false, positionMs: Long = 0) = withContext(Dispatchers.IO) {
        val now = System.currentTimeMillis() / 1000
        val existing = dao.historyEntry(trackId)
        dao.upsertHistory(
            HistoryEntity(
                trackId = trackId,
                playedAt = now,
                playCount = (existing?.playCount ?: 0) + 1,
                skipped = skipped,
                positionMs = positionMs,
            ),
        )
    }

    suspend fun savePosition(trackId: String, positionMs: Long) = withContext(Dispatchers.IO) {
        val existing = dao.historyEntry(trackId) ?: return@withContext
        dao.upsertHistory(existing.copy(positionMs = positionMs))
    }

    suspend fun savedPosition(trackId: String): Long = withContext(Dispatchers.IO) {
        dao.historyEntry(trackId)?.positionMs ?: 0L
    }

    suspend fun saveAiTags(tags: Map<String, AiTag>) = withContext(Dispatchers.IO) {
        val now = System.currentTimeMillis() / 1000
        dao.upsertAiTags(tags.map { (id, tag) ->
            AiTagEntity(id, tag.genres.joinToString("|"), tag.moods.joinToString("|"), now)
        })
    }

    suspend fun loadAiTags(): Map<String, AiTag> = withContext(Dispatchers.IO) {
        dao.allAiTags().associate { e ->
            e.trackId to AiTag(
                genres = e.genres.split("|").filter { it.isNotBlank() },
                moods = e.moods.split("|").filter { it.isNotBlank() },
            )
        }
    }

    // ----- recommendations cache -----

    suspend fun loadCachedShelves(): Pair<List<Shelf>, Long> = withContext(Dispatchers.IO) {
        runCatching {
            if (!recsCacheFile.exists()) return@runCatching emptyList<Shelf>() to 0L
            val obj = json.parseToJsonElement(recsCacheFile.readText()).let { it as kotlinx.serialization.json.JsonObject }
            val shelves = json.decodeFromString<List<Shelf>>(obj["shelves"].toString())
            val ts = obj["generated_at"]?.let { (it as kotlinx.serialization.json.JsonPrimitive).content.toLongOrNull() } ?: 0L
            shelves to ts
        }.getOrDefault(emptyList<Shelf>() to 0L)
    }

    suspend fun saveCachedShelves(shelves: List<Shelf>) = withContext(Dispatchers.IO) {
        runCatching {
            recsCacheFile.parentFile?.mkdirs()
            val obj = kotlinx.serialization.json.buildJsonObject {
                put("generated_at", kotlinx.serialization.json.JsonPrimitive(System.currentTimeMillis() / 1000))
                put("shelves", json.parseToJsonElement(json.encodeToString(shelves)))
            }
            recsCacheFile.writeText(obj.toString())
        }
    }

    suspend fun clearCaches() = withContext(Dispatchers.IO) {
        cacheDir.listFiles()?.forEach { it.deleteRecursively() }
        recsCacheFile.delete()
    }

    fun cacheSizeBytes(): Long {
        fun size(f: File): Long = if (!f.exists()) 0 else if (f.isFile) f.length() else f.listFiles()?.sumOf { size(it) } ?: 0
        return size(cacheDir) + size(recsCacheFile)
    }

    suspend fun refreshRecommendations(
        settings: AppSettings,
        currentTrack: Track?,
    ): Pair<List<Shelf>, String?> = withContext(Dispatchers.IO) {
        val tracks = dao.allTracks().map { it.toModel() }
        val history = dao.allHistory()
        val liked = dao.likedIds().toSet()
        val playlistTracks = dao.allPlaylistTrackIds().toSet()
        val now = System.currentTimeMillis() / 1000
        val aiTags = loadAiTags()
        val local = Recommendations.localShelves(tracks, history, liked, playlistTracks, aiTags, now)
        if (!settings.externalRecs) return@withContext local to null
        val profile = Recommendations.buildProfile(tracks, history, liked, playlistTracks, aiTags, now)
        val queries = Recommendations.buildQueries(profile, currentTrack)
        val onlineShelves = mutableListOf<Shelf>()
        var error: String? = null
        var total = 0
        for (q in queries) {
            if (total >= 20) break
            val res = PythonBridge.searchWithViews(q, 10)
            if (!res.ok) {
                error = res.error
                break
            }
            val candidates = res.value.orEmpty()
            val filtered = Recommendations.filterCandidates(candidates, profile)
            val ranked = Recommendations.rankExternalCandidates(filtered, profile, currentTrack?.displayArtist() ?: "", profile.moods.firstOrNull() ?: "")
            val taken = ranked.take(8).take(20 - total)
            total += taken.size
            if (taken.isNotEmpty()) {
                val title = when {
                    q.endsWith("radio") -> "Похоже на ${currentTrack?.displayTitle() ?: q}"
                    q.endsWith("mix") || q.endsWith("similar") || q.endsWith("songs") -> "Потому что вы слушали ${q.substringBefore(' ')}"
                    else -> "Под настроение: ${profile.moods.firstOrNull() ?: q}"
                }
                onlineShelves.add(Shelf(title, "online", candidates = taken))
            }
        }
        if (onlineShelves.isEmpty() && error != null) {
            // Offline fallback: cached shelves (marked offline) + local shelves.
            val (cached, _) = loadCachedShelves()
            val fallback = cached.map { it.copy(offline = true) } + local
            return@withContext fallback.distinctBy { it.title } to error
        }
        val merged = (onlineShelves + local).distinctBy { it.title }
        saveCachedShelves(merged)
        merged to error
    }

    suspend fun localShelvesNow(): List<Shelf> = withContext(Dispatchers.IO) {
        val tracks = dao.allTracks().map { it.toModel() }
        val history = dao.allHistory()
        val liked = dao.likedIds().toSet()
        val playlistTracks = dao.allPlaylistTrackIds().toSet()
        val now = System.currentTimeMillis() / 1000
        Recommendations.localShelves(tracks, history, liked, playlistTracks, loadAiTags(), now)
    }

    suspend fun aiCategorize(ai: AiClient, config: AiConfig): AiResult<Int> {
        val tracks = withContext(Dispatchers.IO) { dao.allTracks().map { it.toModel() } }
        if (tracks.isEmpty()) return AiResult.Error("Библиотека пуста")
        val existing = loadAiTags()
        val pending = tracks.filter { it.id !in existing }
        if (pending.isEmpty()) return AiResult.Ok(0)
        return when (val r = ai.categorize(config, pending)) {
            is AiResult.Error -> r
            is AiResult.Ok -> {
                saveAiTags(r.value)
                AiResult.Ok(r.value.size)
            }
        }
    }
}
