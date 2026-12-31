package com.minispot.app.data

import kotlin.math.ln

enum class SortMode(val label: String) {
    Title("По названию"),
    Artist("По исполнителю"),
    Added("По дате"),
    Duration("По длительности"),
}

object Search {
    private fun normalize(text: String): String =
        text.lowercase().replace('ё', 'е').map { if (it.isLetterOrDigit()) it else ' ' }.joinToString("").replace(Regex("\\s+"), " ").trim()

    private fun tokens(text: String): List<String> = normalize(text).split(' ').filter { it.isNotBlank() }

    fun fuzzyScore(track: Track, query: String): Int? {
        val q = normalize(query)
        if (q.isEmpty()) return 0
        val haystack = normalize("${track.displayTitle()} ${track.displayArtist()} ${track.album ?: ""}")
        if (haystack.contains(q)) return 1000 - haystack.indexOf(q)
        val qTokens = q.split(' ').filter { it.isNotBlank() }
        val hTokens = haystack.split(' ').filter { it.isNotBlank() }
        var score = 0
        for (qt in qTokens) {
            var best = 0
            for (ht in hTokens) {
                if (ht == qt) best = maxOf(best, 100)
                else if (ht.startsWith(qt)) best = maxOf(best, 80)
                else if (ht.contains(qt)) best = maxOf(best, 60)
                else if (qt.length >= 3 && ht.length >= 3 && isSubsequence(qt, ht)) best = maxOf(best, 30)
            }
            if (best == 0) return null
            score += best
        }
        return score
    }

    private fun isSubsequence(needle: String, hay: String): Boolean {
        var i = 0
        for (c in hay) {
            if (i < needle.length && needle[i] == c) i++
        }
        return i == needle.length
    }

    fun filterAndSort(tracks: List<Track>, query: String, sort: SortMode, desc: Boolean): List<Track> {
        val filtered = if (query.isBlank()) tracks else tracks.mapNotNull { t ->
            fuzzyScore(t, query)?.let { t to it }
        }.sortedByDescending { it.second }.map { it.first }
        val comparator = when (sort) {
            SortMode.Title -> compareBy<Track>({ normalize(it.displayTitle()) }, { normalize(it.displayArtist()) })
            SortMode.Artist -> compareBy<Track>({ normalize(it.displayArtist()) }, { normalize(it.displayTitle()) })
            SortMode.Added -> compareBy<Track> { it.addedAt }
            SortMode.Duration -> compareBy<Track> { it.duration }
        }
        return if (desc) filtered.sortedWith(comparator.reversed()) else filtered.sortedWith(comparator)
    }
}

data class TasteProfile(
    val topArtists: List<String>,
    val genres: List<String>,
    val moods: List<String>,
    val topTrackKeys: List<String>,
    val listenedIds: Set<String>,
    val listenedRecentIds: Set<String>,
    val libraryKeys: Set<String>,
)

object Recommendations {
    private fun normalize(text: String): String =
        text.lowercase().replace('ё', 'е').map { if (it.isLetterOrDigit()) it else ' ' }.joinToString("").replace(Regex("\\s+"), " ").trim()

    private fun key(title: String, artist: String): String = normalize("$title $artist")

    private fun jaccard(a: Set<String>, b: Set<String>): Double {
        if (a.isEmpty() || b.isEmpty()) return 0.0
        val inter = a.count { it in b }
        val union = a.size + b.size - inter
        return if (union == 0) 0.0 else inter.toDouble() / union
    }

    fun buildProfile(
        tracks: List<Track>,
        history: List<HistoryEntity>,
        likedIds: Set<String>,
        playlistIds: Set<String>,
        aiTags: Map<String, AiTag>,
        nowSeconds: Long,
    ): TasteProfile {
        val byId = tracks.associateBy { it.id }
        val artistScore = HashMap<String, Double>()
        val genreScore = HashMap<String, Double>()
        val moodScore = HashMap<String, Double>()
        for (h in history) {
            val track = byId[h.trackId] ?: continue
            val artist = normalize(track.displayArtist())
            if (artist.isNotBlank()) artistScore[artist] = (artistScore[artist] ?: 0.0) + 1.0 + minOf(h.playCount, 5) * 0.2
            val tags = aiTags[h.trackId]
            tags?.genres?.forEach { g -> genreScore[g] = (genreScore[g] ?: 0.0) + 1.0 }
            tags?.moods?.forEach { m -> moodScore[m] = (moodScore[m] ?: 0.0) + 1.0 }
        }
        for (id in likedIds) {
            val track = byId[id] ?: continue
            val artist = normalize(track.displayArtist())
            if (artist.isNotBlank()) artistScore[artist] = (artistScore[artist] ?: 0.0) + 2.0
            aiTags[id]?.genres?.forEach { g -> genreScore[g] = (genreScore[g] ?: 0.0) + 1.5 }
            aiTags[id]?.moods?.forEach { m -> moodScore[m] = (moodScore[m] ?: 0.0) + 1.5 }
        }
        for (id in playlistIds) {
            val track = byId[id] ?: continue
            val artist = normalize(track.displayArtist())
            if (artist.isNotBlank()) artistScore[artist] = (artistScore[artist] ?: 0.0) + 0.5
        }
        val recentCutoff = nowSeconds - 24 * 3600
        val listenedRecent = history.filter { it.playedAt >= recentCutoff }.map { it.trackId }.toSet()
        val topTracks = history.sortedByDescending { it.playedAt }.mapNotNull { h ->
            byId[h.trackId]?.let { key(it.displayTitle(), it.displayArtist()) }
        }.distinct().take(20)
        return TasteProfile(
            topArtists = artistScore.entries.sortedByDescending { it.value }.map { it.key }.take(5),
            genres = genreScore.entries.sortedByDescending { it.value }.map { it.key }.take(3),
            moods = moodScore.entries.sortedByDescending { it.value }.map { it.key }.take(3),
            topTrackKeys = topTracks,
            listenedIds = history.map { it.trackId }.toSet(),
            listenedRecentIds = listenedRecent,
            libraryKeys = tracks.map { key(it.displayTitle(), it.displayArtist()) }.toSet(),
        )
    }

    fun localShelves(
        tracks: List<Track>,
        history: List<HistoryEntity>,
        likedIds: Set<String>,
        playlistIds: Set<String>,
        aiTags: Map<String, AiTag>,
        nowSeconds: Long,
    ): List<Shelf> {
        val profile = buildProfile(tracks, history, likedIds, playlistIds, aiTags, nowSeconds)
        val byId = tracks.associateBy { it.id }
        val shelves = mutableListOf<Shelf>()
        val played = profile.listenedIds
        val recent = profile.listenedRecentIds

        // Because you listened to <artist>
        val topArtist = profile.topArtists.firstOrNull()
        if (topArtist != null) {
            val ids = tracks.filter {
                it.id !in played && normalize(it.displayArtist()) == topArtist
            }.sortedByDescending { it.addedAt }.take(10).map { it.id }
            if (ids.isNotEmpty()) {
                val label = tracks.firstOrNull { normalize(it.displayArtist()) == topArtist }?.displayArtist() ?: topArtist
                shelves.add(Shelf("Потому что вы слушали $label", "artist", ids))
            }
        }

        // Mood
        val topMood = profile.moods.firstOrNull()
        if (topMood != null) {
            val moodTracks = tracks.filter { t ->
                t.id !in played && aiTags[t.id]?.moods?.any { it.equals(topMood, ignoreCase = true) } == true
            }.sortedByDescending { it.addedAt }.take(10).map { it.id }
            if (moodTracks.isNotEmpty()) shelves.add(Shelf("Под настроение: $topMood", "mood", moodTracks))
        }

        // Long time no listen / new for you (local)
        val newIds = tracks.filter { it.id !in played }.sortedByDescending { it.addedAt }.take(10).map { it.id }
        if (newIds.isNotEmpty()) shelves.add(Shelf("Новое для вас", "new", newIds))

        val old = history.sortedBy { it.playedAt }.mapNotNull { h -> byId[h.trackId]?.takeIf { it.id !in recent }?.id }.distinct().take(10)
        if (old.isNotEmpty()) shelves.add(Shelf("Давно не слушали", "old", old))

        val liked = likedIds.mapNotNull { byId[it]?.id }.take(10)
        if (liked.isNotEmpty()) shelves.add(Shelf("Избранное", "liked", liked))

        return shelves
    }

    /** External candidate filter: skip library tracks, recently played, too short/long and duplicates. */
    fun filterCandidates(
        candidates: List<RecCandidate>,
        profile: TasteProfile,
        minDuration: Int = 30,
        maxDuration: Int = 900,
    ): List<RecCandidate> {
        val seen = HashSet<String>()
        return candidates.filter { c ->
            if (c.url.isBlank()) return@filter false
            if (c.duration in 1 until minDuration || c.duration > maxDuration) return@filter false
            val k = key(c.title, c.artist)
            if (k in profile.libraryKeys) return@filter false
            if (profile.topTrackKeys.any { it == k }) return@filter false
            if (c.url in seen || !seen.add(k)) return@filter false
            true
        }
    }

    fun rankExternalCandidates(
        candidates: List<RecCandidate>,
        profile: TasteProfile,
        sourceArtist: String = "",
        sourceMood: String = "",
    ): List<RecCandidate> {
        if (candidates.isEmpty()) return emptyList()
        val maxViews = candidates.maxOf { it.viewCount.coerceAtLeast(0) }.coerceAtLeast(1)
        val seen = HashSet<String>()
        val filtered = candidates.filter { c ->
            val k = key(c.title, c.artist)
            if (k in profile.libraryKeys || k in profile.topTrackKeys) return@filter false
            if (c.duration in 1 until 30 || c.duration > 900) return@filter false
            seen.add(k)
        }
        val ranked = filtered.map { c ->
            val tokens = normalize("${c.title} ${c.artist}").split(' ').filter { it.isNotBlank() }.toSet()
            val artistTokens = normalize(sourceArtist).split(' ').filter { it.isNotBlank() }.toSet()
            val moodTokens = normalize(sourceMood).split(' ').filter { it.isNotBlank() }.toSet()
            val profileTokens = (profile.topArtists + profile.genres + profile.moods).joinToString(" ").let { normalize(it) }
                .split(' ').filter { it.isNotBlank() }.toSet()
            val content = 0.5 * jaccard(tokens, profileTokens) + 0.3 * jaccard(tokens, artistTokens) + 0.2 * jaccard(tokens, moodTokens)
            val popularity = ln(1.0 + c.viewCount.coerceAtLeast(0).toDouble()) / ln(1.0 + maxViews.toDouble())
            val novelty = if (key(c.title, c.artist) in profile.libraryKeys) 0.0 else 1.0
            val score = 0.5 * content + 0.3 * popularity + 0.2 * novelty
            c.copy(score = score)
        }
        return ranked.sortedByDescending { it.score }
    }

    fun buildQueries(profile: TasteProfile, current: Track?, maxQueries: Int = 5): List<String> {
        val queries = mutableListOf<String>()
        profile.topArtists.take(2).forEach { queries.add("$it mix") }
        if (profile.topArtists.size > 1) queries.add("${profile.topArtists[1]} similar")
        if (current != null) queries.add("${current.displayArtist()} ${current.displayTitle()} radio")
        val genre = profile.genres.firstOrNull()
        val mood = profile.moods.firstOrNull()
        if (genre != null || mood != null) {
            queries.add(listOfNotNull(genre, mood, "music").joinToString(" "))
        }
        if (queries.size < 3) {
            profile.topArtists.take(3).forEach { queries.add("$it songs") }
        }
        return queries.distinct().take(maxQueries.coerceIn(3, 5))
    }
}

/** Parsing helpers for import files (Spotify CSV, Yandex/YouTube/SoundCloud/VK exports). */
data class ImportRow(val title: String, val artist: String, val duration: Int = 0)

object ImportParsing {
    fun parseCsv(text: String): List<ImportRow> {
        val lines = text.lines().filter { it.isNotBlank() }
        if (lines.isEmpty()) return emptyList()
        val header = splitCsvLine(lines.first()).map { it.trim().lowercase() }
        val hasHeader = header.any { it in setOf("title", "track", "track name", "name", "название", "song") }
        val titleIdx = header.indexOfFirst { it in setOf("title", "track", "track name", "name", "название", "song") }
        val artistIdx = header.indexOfFirst { it in setOf("artist", "artists", "artist name", "artist name(s)", "исполнитель", "performer", "author") }
        val durIdx = header.indexOfFirst { it in setOf("duration", "duration_ms", "длительность", "length") }
        val dataLines = if (hasHeader) lines.drop(1) else lines
        return dataLines.mapNotNull { line ->
            val cells = splitCsvLine(line)
            if (hasHeader && titleIdx >= 0) {
                val title = cells.getOrNull(titleIdx)?.trim().orEmpty()
                val artist = cells.getOrNull(artistIdx)?.trim().orEmpty()
                if (title.isBlank() && artist.isBlank()) return@mapNotNull null
                val durRaw = cells.getOrNull(durIdx)?.trim()?.toLongOrNull() ?: 0L
                val duration = if (durRaw > 10_000) (durRaw / 1000).toInt() else durRaw.toInt()
                ImportRow(title, artist, duration)
            } else {
                // Simple "Artist - Title" lines.
                val raw = cells.joinToString(",").trim().trim('"')
                if (raw.isBlank()) return@mapNotNull null
                val sep = raw.indexOf(" - ")
                if (sep > 0) ImportRow(raw.substring(sep + 3).trim(), raw.substring(0, sep).trim()) else ImportRow(raw, "")
            }
        }
    }

    private fun splitCsvLine(line: String): List<String> {
        val out = mutableListOf<String>()
        val cur = StringBuilder()
        var inQuotes = false
        var i = 0
        while (i < line.length) {
            val c = line[i]
            when {
                c == '"' && inQuotes && i + 1 < line.length && line[i + 1] == '"' -> {
                    cur.append('"'); i++
                }
                c == '"' -> inQuotes = !inQuotes
                c == ',' && !inQuotes -> {
                    out.add(cur.toString()); cur.clear()
                }
                else -> cur.append(c)
            }
            i++
        }
        out.add(cur.toString())
        return out
    }
}
