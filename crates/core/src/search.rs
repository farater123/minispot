use crate::track::Track;
use crate::user_data::SortKey;

/// Case-insensitive subsequence match with a relevance score.
///
/// Returns `None` when the query is not a subsequence of the haystack and
/// `Some(score)` otherwise. Higher is better. Contiguous matches, matches at
/// word starts and matches near the beginning of the string score higher.
pub fn fuzzy_score(haystack: &str, query: &str) -> Option<i32> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Some(0);
    }
    let query: Vec<char> = query.chars().collect();
    let hay: Vec<char> = haystack.to_lowercase().chars().collect();

    let mut qi = 0usize;
    let mut score = 0i32;
    let mut previous_match: Option<usize> = None;
    let mut first_match: Option<usize> = None;

    for (i, &ch) in hay.iter().enumerate() {
        if qi >= query.len() {
            break;
        }
        // Allow query whitespace to match any whitespace.
        let matches = if query[qi].is_whitespace() {
            ch.is_whitespace()
        } else {
            ch == query[qi]
        };
        if !matches {
            continue;
        }
        if first_match.is_none() {
            first_match = Some(i);
        }
        let mut bonus = 1;
        // Consecutive character bonus.
        if previous_match == Some(i.saturating_sub(1)) && i > 0 {
            bonus += 4;
        }
        // Word-start bonus.
        let is_word_start = i == 0 || !hay[i - 1].is_alphanumeric();
        if is_word_start {
            bonus += 3;
        }
        score += bonus;
        previous_match = Some(i);
        qi += 1;
    }

    if qi < query.len() {
        return None;
    }
    // Prefer matches near the start.
    if let Some(first) = first_match {
        score -= (first as i32).min(12) / 2;
    }
    Some(score)
}

/// Best fuzzy score of `query` against a track's title, artist and album.
/// An empty query matches everything with score 0.
pub fn track_match_score(track: &Track, query: &str) -> Option<i32> {
    let query = query.trim();
    if query.is_empty() {
        return Some(0);
    }
    let mut best = fuzzy_score(track.display_title(), query).map(|s| s + 2);
    for field in [track.display_artist(), track.display_album().unwrap_or("")] {
        if field.is_empty() {
            continue;
        }
        if let Some(score) = fuzzy_score(field, query) {
            best = Some(best.map_or(score, |b| b.max(score)));
        }
    }
    // Also match the full "Artist - Title" form so "aphex window" works.
    let combined = format!("{} {}", track.display_artist(), track.display_title());
    if let Some(score) = fuzzy_score(&combined, query) {
        best = Some(best.map_or(score, |b| b.max(score)));
    }
    best
}

/// Filter tracks by a fuzzy query, keeping the library order.
pub fn filter_tracks<'a>(tracks: &'a [Track], query: &str) -> Vec<&'a Track> {
    let query = query.trim();
    if query.is_empty() {
        return tracks.iter().collect();
    }
    tracks
        .iter()
        .filter(|track| track_match_score(track, query).is_some())
        .collect()
}

/// Search across the whole library, best matches first.
pub fn search_tracks<'a>(tracks: &'a [Track], query: &str) -> Vec<&'a Track> {
    let query = query.trim();
    if query.is_empty() {
        return tracks.iter().collect();
    }
    let mut scored: Vec<(i32, usize, &Track)> = tracks
        .iter()
        .enumerate()
        .filter_map(|(i, track)| track_match_score(track, query).map(|score| (score, i, track)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, track)| track).collect()
}

/// Sort tracks in place by the selected key.
pub fn sort_tracks(tracks: &mut [Track], key: SortKey, descending: bool) {
    fn name_key(s: &str) -> String {
        s.trim().to_lowercase()
    }
    tracks.sort_by(|a, b| {
        let ord = match key {
            SortKey::Title => name_key(a.display_title())
                .cmp(&name_key(b.display_title()))
                .then_with(|| name_key(a.display_artist()).cmp(&name_key(b.display_artist()))),
            SortKey::Artist => name_key(a.display_artist())
                .cmp(&name_key(b.display_artist()))
                .then_with(|| name_key(a.display_title()).cmp(&name_key(b.display_title()))),
            SortKey::AddedAt => a.added_at.cmp(&b.added_at),
            SortKey::Duration => a.duration.cmp(&b.duration),
        };
        if descending { ord.reverse() } else { ord }.then_with(|| a.id.cmp(&b.id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(
        id: &str,
        title: &str,
        artist: &str,
        album: Option<&str>,
        added: i64,
        dur: u32,
    ) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.map(str::to_string),
            duration: dur,
            path: format!("audio/{id}.mp3"),
            cover_path: None,
            added_at: added,
            tg_msg_id: 1,
            source: None,
            source_url: None,
            content_hash: None,
            cached_path: None,
            stream_headers: None,
        }
    }

    fn sample() -> Vec<Track> {
        vec![
            track(
                "1",
                "Windowlicker",
                "Aphex Twin",
                Some("Windowlicker"),
                100,
                366,
            ),
            track("2", "Clocks", "Coldplay", Some("A Rush of Blood"), 300, 320),
            track("3", "Yellow", "Coldplay", Some("Parachutes"), 200, 267),
            track(
                "4",
                "Xtal",
                "Aphex Twin",
                Some("Selected Ambient Works"),
                400,
                296,
            ),
        ]
    }

    #[test]
    fn fuzzy_matches_subsequences() {
        assert!(fuzzy_score("Windowlicker", "wnd").is_some());
        assert!(fuzzy_score("Windowlicker", "win").is_some());
        assert!(fuzzy_score("Windowlicker", "xyz").is_none());
        assert!(fuzzy_score("Windowlicker", "cl").is_none());
        assert_eq!(fuzzy_score("anything", "  "), Some(0));
        // Case-insensitive.
        assert!(fuzzy_score("Aphex Twin", "APHEX").is_some());
    }

    #[test]
    fn fuzzy_prefers_contiguous_and_word_start_matches() {
        let contiguous = fuzzy_score("Clocks", "clo").expect("match");
        let scattered = fuzzy_score("C x l x o x", "clo").expect("match");
        assert!(contiguous > scattered, "{contiguous} > {scattered}");
        let word_start = fuzzy_score("Aphex Twin", "tw").expect("match");
        let middle = fuzzy_score("Batwoman", "tw").expect("match");
        assert!(word_start > middle, "{word_start} > {middle}");
    }

    #[test]
    fn tracks_match_title_artist_album_and_combined() {
        let tracks = sample();
        assert_eq!(
            search_tracks(&tracks, "clocks")
                .first()
                .map(|t| t.id.as_str()),
            Some("2")
        );
        assert_eq!(search_tracks(&tracks, "coldplay").len(), 2);
        assert_eq!(
            search_tracks(&tracks, "parachutes")
                .first()
                .map(|t| t.id.as_str()),
            Some("3")
        );
        assert_eq!(
            search_tracks(&tracks, "aphex xtal")
                .first()
                .map(|t| t.id.as_str()),
            Some("4")
        );
        assert!(search_tracks(&tracks, "zzzzz").is_empty());
        assert_eq!(filter_tracks(&tracks, "").len(), 4);
    }

    #[test]
    fn search_orders_best_match_first() {
        let tracks = sample();
        let results = search_tracks(&tracks, "coldplay clocks");
        assert_eq!(results.first().map(|t| t.id.as_str()), Some("2"));
    }

    #[test]
    fn sorting_by_each_key() {
        let mut tracks = sample();
        sort_tracks(&mut tracks, SortKey::Title, false);
        let titles: Vec<&str> = tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Clocks", "Windowlicker", "Xtal", "Yellow"]);

        sort_tracks(&mut tracks, SortKey::Artist, false);
        let artists: Vec<&str> = tracks.iter().map(|t| t.artist.as_str()).collect();
        assert_eq!(
            artists,
            ["Aphex Twin", "Aphex Twin", "Coldplay", "Coldplay"]
        );

        sort_tracks(&mut tracks, SortKey::AddedAt, true);
        let ids: Vec<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["4", "2", "3", "1"]);

        sort_tracks(&mut tracks, SortKey::Duration, false);
        let durs: Vec<u32> = tracks.iter().map(|t| t.duration).collect();
        assert_eq!(durs, [267, 296, 320, 366]);
    }
}
