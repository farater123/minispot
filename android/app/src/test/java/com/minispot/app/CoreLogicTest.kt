package com.minispot.app

import com.minispot.app.data.AiProviders
import com.minispot.app.data.AiTag
import com.minispot.app.data.HistoryEntity
import com.minispot.app.data.ImportParsing
import com.minispot.app.data.RecCandidate
import com.minispot.app.data.Recommendations
import com.minispot.app.data.Search
import com.minispot.app.data.SortMode
import com.minispot.app.data.Track
import com.minispot.app.data.maskSecret
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreLogicTest {
    private fun track(id: String, title: String, artist: String, duration: Int = 180, addedAt: Long = 1) =
        Track(id = id, title = title, artist = artist, duration = duration, path = "audio/$id.mp3", addedAt = addedAt)

    @Test
    fun fuzzySearchMatchesTitleArtistAndCyrillic() {
        val t = track("1", "Ночной город", "Кино", addedAt = 10)
        assertNotNull(Search.fuzzyScore(t, "ноч"))
        assertNotNull(Search.fuzzyScore(t, "кино"))
        assertNotNull(Search.fuzzyScore(t, "ночной гор"))
        assertNull(Search.fuzzyScore(t, "металлика"))
    }

    @Test
    fun filterAndSortHonoursQueryAndDirection() {
        val tracks = listOf(
            track("1", "Alpha", "B", 100, 1),
            track("2", "Beta", "A", 300, 3),
            track("3", "Gamma", "C", 200, 2),
        )
        val byTitle = Search.filterAndSort(tracks, "", SortMode.Title, false)
        assertEquals(listOf("1", "2", "3"), byTitle.map { it.id })
        val byDurationDesc = Search.filterAndSort(tracks, "", SortMode.Duration, true)
        assertEquals(listOf("2", "3", "1"), byDurationDesc.map { it.id })
        val filtered = Search.filterAndSort(tracks, "bet", SortMode.Title, false)
        assertEquals(listOf("2"), filtered.map { it.id })
    }

    @Test
    fun localShelvesUseHistoryLikesAndTags() {
        val tracks = listOf(
            track("1", "A", "Artist One"),
            track("2", "B", "Artist One"),
            track("3", "C", "Artist Two"),
            track("4", "D", "Artist Three"),
        )
        val history = listOf(HistoryEntity("1", 100, 3, false, 0))
        val tags = mapOf(
            "1" to AiTag(listOf("rock"), listOf("calm")),
            "2" to AiTag(listOf("rock"), listOf("calm")),
        )
        val shelves = Recommendations.localShelves(tracks, history, setOf("2"), emptySet(), tags, nowSeconds = 10_000)
        assertTrue(shelves.any { it.title.contains("Artist One") })
        assertTrue(shelves.any { it.title.startsWith("Под настроение") })
        assertTrue(shelves.any { it.title == "Новое для вас" })
        assertTrue(shelves.any { it.title == "Избранное" })
    }

    @Test
    fun externalCandidatesAreFilteredAndRanked() {
        val tracks = listOf(track("1", "Known", "Artist"))
        val profile = Recommendations.buildProfile(tracks, emptyList(), emptySet(), emptySet(), emptyMap(), 1000)
        val candidates = listOf(
            RecCandidate("Known", "Artist", "https://y/known", 180, viewCount = 100),
            RecCandidate("Too short", "X", "https://y/short", 10, viewCount = 100),
            RecCandidate("Good", "Artist", "https://y/good", 180, viewCount = 1000),
            RecCandidate("Good", "Artist", "https://y/good2", 180, viewCount = 1000),
        )
        val filtered = Recommendations.filterCandidates(candidates, profile)
        assertEquals(1, filtered.size)
        val ranked = Recommendations.rankExternalCandidates(candidates, profile, "Artist", "calm")
        assertTrue(ranked.isNotEmpty())
        assertTrue(ranked.all { it.title != "Known" && it.title != "Too short" })
        assertTrue(ranked.first().score >= ranked.last().score)
    }

    @Test
    fun queriesAreBoundedToFive() {
        val profile = com.minispot.app.data.TasteProfile(
            topArtists = listOf("a", "b", "c"),
            genres = listOf("rock"),
            moods = listOf("calm"),
            topTrackKeys = emptyList(),
            listenedIds = emptySet(),
            listenedRecentIds = emptySet(),
            libraryKeys = emptySet(),
        )
        val queries = Recommendations.buildQueries(profile, track("1", "Song", "Singer"))
        assertTrue(queries.size in 3..5)
        assertTrue(queries.any { it.contains("radio") })
    }

    @Test
    fun csvParsingSupportsSpotifyHeaderAndSimpleLines() {
        val csv = "Track Name,Artist Name,Duration_ms\nSong One,Artist A,200000\n\"Song, Two\",Artist B,300000\n"
        val rows = ImportParsing.parseCsv(csv)
        assertEquals(2, rows.size)
        assertEquals("Song One", rows[0].title)
        assertEquals("Artist A", rows[0].artist)
        assertEquals(200, rows[0].duration)
        assertEquals("Song, Two", rows[1].title)
        val simple = ImportParsing.parseCsv("Artist X - Title Y\n")
        assertEquals(1, simple.size)
        assertEquals("Title Y", simple[0].title)
        assertEquals("Artist X", simple[0].artist)
    }

    @Test
    fun providersAndSecretMasking() {
        assertTrue(AiProviders.isAllowedBaseUrl("https://api.openai.com/v1"))
        assertTrue(AiProviders.isAllowedBaseUrl("http://127.0.0.1:11434/v1"))
        assertFalse(AiProviders.isAllowedBaseUrl("http://example.com/v1"))
        assertFalse(AiProviders.isAllowedBaseUrl("ftp://example.com"))
        assertEquals("sk-***", maskSecret("sk-123456789"))
        assertEquals("tc_***", maskSecret("tc_live_abcdef"))
        assertEquals("", maskSecret(""))
    }
}
