package com.minispot.app.data

import android.content.Context
import androidx.room.Dao
import androidx.room.Database
import androidx.room.Entity
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.PrimaryKey
import androidx.room.Query
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.room.Transaction
import androidx.room.Update
import kotlinx.coroutines.flow.Flow

@Entity(tableName = "tracks")
data class TrackEntity(
    @PrimaryKey val id: String,
    val title: String,
    val artist: String,
    val album: String?,
    val duration: Int,
    val path: String,
    val coverPath: String?,
    val addedAt: Long,
    val tgMsgId: Long,
)

@Entity(tableName = "playlists")
data class PlaylistEntity(
    @PrimaryKey val id: String,
    val name: String,
    val createdAt: Long,
)

@Entity(tableName = "playlist_tracks", primaryKeys = ["playlistId", "trackId"])
data class PlaylistTrackEntity(
    val playlistId: String,
    val trackId: String,
    val position: Int,
)

@Entity(tableName = "likes")
data class LikeEntity(
    @PrimaryKey val trackId: String,
    val likedAt: Long,
)

@Entity(tableName = "history")
data class HistoryEntity(
    @PrimaryKey val trackId: String,
    val playedAt: Long,
    val playCount: Int,
    val skipped: Boolean,
    val positionMs: Long,
)

@Entity(tableName = "ai_tags")
data class AiTagEntity(
    @PrimaryKey val trackId: String,
    val genres: String,
    val moods: String,
    val updatedAt: Long,
)

fun TrackEntity.toModel() = Track(
    id = id, title = title, artist = artist, album = album, duration = duration,
    path = path, coverPath = coverPath, addedAt = addedAt, tgMsgId = tgMsgId,
)

fun Track.toEntity() = TrackEntity(
    id = id, title = title, artist = artist, album = album, duration = duration,
    path = path, coverPath = coverPath, addedAt = addedAt, tgMsgId = tgMsgId,
)

@Dao
interface LibraryDao {
    @Query("SELECT * FROM tracks ORDER BY addedAt DESC")
    fun tracksFlow(): Flow<List<TrackEntity>>

    @Query("SELECT * FROM tracks")
    suspend fun allTracks(): List<TrackEntity>

    @Query("SELECT * FROM tracks WHERE id = :id")
    suspend fun track(id: String): TrackEntity?

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertTracks(tracks: List<TrackEntity>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertTrack(track: TrackEntity)

    @Query("DELETE FROM tracks WHERE id = :id")
    suspend fun deleteTrack(id: String)

    @Query("DELETE FROM tracks WHERE id NOT IN (:keep)")
    suspend fun deleteTracksNotIn(keep: List<String>)

    @Query("SELECT * FROM playlists ORDER BY createdAt")
    fun playlistsFlow(): Flow<List<PlaylistEntity>>

    @Query("SELECT * FROM playlists WHERE id = :id")
    suspend fun playlist(id: String): PlaylistEntity?

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertPlaylist(playlist: PlaylistEntity)

    @Query("DELETE FROM playlists WHERE id = :id")
    suspend fun deletePlaylist(id: String)

    @Query("SELECT * FROM playlist_tracks WHERE playlistId = :playlistId ORDER BY position")
    fun playlistTracksFlow(playlistId: String): Flow<List<PlaylistTrackEntity>>

    @Query("SELECT trackId FROM playlist_tracks")
    suspend fun allPlaylistTrackIds(): List<String>

    @Query("SELECT * FROM playlist_tracks ORDER BY playlistId, position")
    fun allPlaylistTracksFlow(): Flow<List<PlaylistTrackEntity>>

    @Query("SELECT * FROM playlist_tracks WHERE playlistId = :playlistId ORDER BY position")
    suspend fun playlistTracks(playlistId: String): List<PlaylistTrackEntity>

    @Query("SELECT COALESCE(MAX(position), -1) FROM playlist_tracks WHERE playlistId = :playlistId")
    suspend fun maxPlaylistPosition(playlistId: String): Int

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertPlaylistTrack(entry: PlaylistTrackEntity)

    @Query("DELETE FROM playlist_tracks WHERE playlistId = :playlistId AND trackId = :trackId")
    suspend fun removeFromPlaylist(playlistId: String, trackId: String)

    @Query("UPDATE playlist_tracks SET position = :position WHERE playlistId = :playlistId AND trackId = :trackId")
    suspend fun setPlaylistPosition(playlistId: String, trackId: String, position: Int)

    @Query("DELETE FROM playlist_tracks WHERE playlistId = :playlistId")
    suspend fun clearPlaylistTracks(playlistId: String)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertPlaylistTracks(entries: List<PlaylistTrackEntity>)

    @Transaction
    suspend fun reorderPlaylist(playlistId: String, orderedTrackIds: List<String>) {
        clearPlaylistTracks(playlistId)
        upsertPlaylistTracks(
            orderedTrackIds.mapIndexed { index, id -> PlaylistTrackEntity(playlistId, id, index) },
        )
    }

    @Query("SELECT * FROM likes ORDER BY likedAt DESC")
    fun likesFlow(): Flow<List<LikeEntity>>

    @Query("SELECT trackId FROM likes")
    suspend fun likedIds(): List<String>

    @Query("SELECT EXISTS(SELECT 1 FROM likes WHERE trackId = :trackId)")
    suspend fun isLiked(trackId: String): Boolean

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun like(like: LikeEntity)

    @Query("DELETE FROM likes WHERE trackId = :trackId")
    suspend fun unlike(trackId: String)

    @Query("SELECT * FROM history ORDER BY playedAt DESC")
    fun historyFlow(): Flow<List<HistoryEntity>>

    @Query("SELECT * FROM history")
    suspend fun allHistory(): List<HistoryEntity>

    @Query("SELECT * FROM history WHERE trackId = :trackId")
    suspend fun historyEntry(trackId: String): HistoryEntity?

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertHistory(entry: HistoryEntity)

    @Query("DELETE FROM history")
    suspend fun clearHistory()

    @Query("SELECT * FROM ai_tags")
    suspend fun allAiTags(): List<AiTagEntity>

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertAiTags(tags: List<AiTagEntity>)
}

@Database(
    entities = [TrackEntity::class, PlaylistEntity::class, PlaylistTrackEntity::class, LikeEntity::class, HistoryEntity::class, AiTagEntity::class],
    version = 1,
    exportSchema = false,
)
abstract class AppDatabase : RoomDatabase() {
    abstract fun libraryDao(): LibraryDao

    companion object {
        @Volatile private var instance: AppDatabase? = null

        fun get(context: Context): AppDatabase =
            instance ?: synchronized(this) {
                instance ?: Room.databaseBuilder(
                    context.applicationContext,
                    AppDatabase::class.java,
                    "minispot.db",
                ).fallbackToDestructiveMigration().build().also { instance = it }
            }
    }
}
