package com.minispot.app.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class Track(
    val id: String,
    val title: String = "",
    val artist: String = "",
    val album: String? = null,
    val duration: Int = 0,
    val path: String = "",
    @SerialName("cover_path") val coverPath: String? = null,
    @SerialName("added_at") val addedAt: Long = 0,
    @SerialName("tg_msg_id") val tgMsgId: Long = 0,
) {
    fun displayTitle(): String = title.ifBlank { "Без названия" }
    fun displayArtist(): String = artist.ifBlank { "Неизвестный исполнитель" }
}

@Serializable
data class SearchResult(
    val title: String,
    val artist: String,
    val url: String,
    val duration: Int = 0,
    val thumbnail: String? = null,
    val source: String = "youtube",
    val id: String = "",
)

@Serializable
data class StreamInfo(
    val url: String,
    val headers: Map<String, String> = emptyMap(),
    val title: String = "",
    val artist: String = "",
    val duration: Int = 0,
    val thumbnail: String? = null,
)

@Serializable
data class RecCandidate(
    val title: String,
    val artist: String,
    val url: String,
    val duration: Int = 0,
    val thumbnail: String? = null,
    val viewCount: Long = 0,
    val score: Double = 0.0,
    val query: String = "",
)

@Serializable
data class Shelf(
    val title: String,
    val reason: String = "",
    val trackIds: List<String> = emptyList(),
    val candidates: List<RecCandidate> = emptyList(),
    val offline: Boolean = false,
)

@Serializable
data class AiTag(val genres: List<String> = emptyList(), val moods: List<String> = emptyList())

@Serializable
data class PlaylistExport(val name: String, val trackIds: List<String>)
