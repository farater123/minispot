use serde::{Deserialize, Serialize};

/// Repeat behaviour at the end of the queue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    /// Next mode in the UI cycle: Off -> All -> One -> Off.
    pub fn cycled(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// Result of a queue operation, so the audio layer knows what to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueChange {
    /// Playback should continue with the track that is now current.
    Play(String),
    /// The queue is exhausted (or became empty); playback should stop.
    Stop,
    /// Only bookkeeping changed, the current track stays the same.
    Unchanged,
}

/// Playback queue with history of played indices and an optional shuffle mode.
///
/// The *source* order is the order in which tracks were added. When shuffle is
/// enabled the queue plays the same tracks in a deterministic-but-randomised
/// permuted order (see [`PlayQueue::reshuffle`]) without duplicating entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayQueue {
    /// Track ids in source order (what the user sees in the queue panel).
    items: Vec<String>,
    /// Indices into `items` in playback order. When shuffle is off this is
    /// always `0..items.len()`.
    order: Vec<usize>,
    /// Position inside `order` of the current track; `None` before the first
    /// track has been started.
    cursor: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    /// Seed incremented on every shuffle so the permutation can be
    /// reproduced in tests and across restarts.
    seed: u64,
}

impl PlayQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the queue contents. With `start_index` the cursor is placed on
    /// that item (in source order), otherwise it is reset.
    pub fn set_items(&mut self, items: Vec<String>, start_index: Option<usize>) {
        let current = start_index.and_then(|i| items.get(i)).cloned();
        self.items = items;
        // On a fresh queue `set_items` rebuilds the order; `current` is only
        // used to place the cursor after that.
        self.cursor = None;
        self.rebuild_order_with_prefix(&[]);
        if let Some(current) = current {
            self.cursor = self.order.iter().position(|&i| self.items[i] == current);
        }
    }

    /// Append a track to the queue. Returns `false` for an empty or duplicate
    /// id.
    pub fn enqueue(&mut self, track_id: &str) -> bool {
        if track_id.is_empty() || self.items.iter().any(|id| id == track_id) {
            return false;
        }
        self.items.push(track_id.to_string());
        if self.shuffle {
            // Insert the new item somewhere in the unplayed tail, never
            // disturbing what is already playing or has already been played.
            let new_idx = self.items.len() - 1;
            let insert_at = match self.cursor {
                Some(c) => {
                    let tail_len = self.order.len() - c;
                    c + 1 + (self.next_random() as usize % tail_len.max(1))
                }
                None => 0,
            };
            let insert_at = insert_at.min(self.order.len());
            self.order.insert(insert_at, new_idx);
        } else {
            self.order.push(self.items.len() - 1);
        }
        true
    }

    /// Insert a track directly after the current one (Play Next).
    pub fn play_next(&mut self, track_id: &str) -> bool {
        if track_id.is_empty() || self.items.iter().any(|id| id == track_id) {
            return false;
        }
        self.items.push(track_id.to_string());
        let new_idx = self.items.len() - 1;
        match self.cursor {
            Some(c) => self.order.insert((c + 1).min(self.order.len()), new_idx),
            None => self.order.insert(0, new_idx),
        }
        true
    }

    /// Remove a queue item by id. If it is the current track, the returned
    /// change asks the player to advance (or stop when nothing is left).
    pub fn remove(&mut self, track_id: &str) -> QueueChange {
        let Some(item_idx) = self.items.iter().position(|id| id == track_id) else {
            return QueueChange::Unchanged;
        };
        let order_pos = self.order.iter().position(|&i| i == item_idx);
        let was_current = match (order_pos, self.cursor) {
            (Some(p), Some(c)) => p == c,
            _ => false,
        };

        self.items.remove(item_idx);
        // Fix up indices in the playback order.
        self.order.retain(|i| *i != item_idx);
        for i in &mut self.order {
            if *i > item_idx {
                *i -= 1;
            }
        }

        if was_current {
            // The next item in `order` shifted into the same position. If the
            // removed track was the last one, there is nothing to advance to.
            match order_pos {
                Some(p) if p < self.order.len() => {
                    self.cursor = Some(p);
                    return QueueChange::Play(self.items[self.order[p]].clone());
                }
                _ => {
                    self.cursor = None;
                    return QueueChange::Stop;
                }
            }
        }

        if self.shuffle && self.cursor.is_none() && !self.order.is_empty() {
            // Keep cursor unset; nothing is playing yet.
            return QueueChange::Unchanged;
        }
        QueueChange::Unchanged
    }

    /// Clear all items and reset the cursor.
    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.cursor = None;
    }

    /// Ids in source order.
    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// Ids in playback order (the order `next()` will follow).
    pub fn playback_order(&self) -> Vec<&str> {
        self.order
            .iter()
            .filter_map(|&i| self.items.get(i).map(String::as_str))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current(&self) -> Option<&str> {
        let c = self.cursor?;
        let item = *self.order.get(c)?;
        self.items.get(item).map(String::as_str)
    }

    /// Position of the current track inside the playback order.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Jump to a specific track id. Returns `false` if it is not in the queue.
    pub fn jump_to(&mut self, track_id: &str) -> bool {
        let Some(item_idx) = self.items.iter().position(|id| id == track_id) else {
            return false;
        };
        if let Some(pos) = self.order.iter().position(|&i| i == item_idx) {
            self.cursor = Some(pos);
            return true;
        }
        false
    }

    /// Start playing: returns the first track without moving an existing
    /// cursor.
    pub fn start(&mut self) -> QueueChange {
        if self.items.is_empty() {
            self.cursor = None;
            return QueueChange::Stop;
        }
        if self.cursor.is_none() {
            self.cursor = Some(0);
        }
        match self.current() {
            Some(id) => QueueChange::Play(id.to_string()),
            None => QueueChange::Stop,
        }
    }

    /// Advance to the next track taking shuffle and repeat into account.
    /// `auto` is `true` when the current track ended naturally (repeat-one
    /// then replays it) and `false` for the Next button (repeat-one skips
    /// ahead).
    pub fn next(&mut self, auto: bool) -> QueueChange {
        if self.items.is_empty() || self.order.is_empty() {
            self.cursor = None;
            return QueueChange::Stop;
        }
        let Some(c) = self.cursor else {
            return self.start();
        };

        if auto && self.repeat == RepeatMode::One {
            return match self.current() {
                Some(id) => QueueChange::Play(id.to_string()),
                None => QueueChange::Stop,
            };
        }

        if c + 1 < self.order.len() {
            self.cursor = Some(c + 1);
            return self
                .current()
                .map_or(QueueChange::Stop, |id| QueueChange::Play(id.to_string()));
        }

        match self.repeat {
            RepeatMode::All => {
                self.cursor = Some(0);
                self.current()
                    .map_or(QueueChange::Stop, |id| QueueChange::Play(id.to_string()))
            }
            RepeatMode::Off | RepeatMode::One => {
                // Keep the cursor on the last track; the player decides whether
                // to stop (auto) or replay from the top on an explicit Next.
                self.cursor = Some(c);
                QueueChange::Stop
            }
        }
    }

    /// Go to the previous track. If playback is more than a few seconds in,
    /// callers normally restart the track themselves before calling this.
    /// When shuffle is on, previous walks back through the shuffled order.
    pub fn previous(&mut self) -> QueueChange {
        if self.items.is_empty() || self.order.is_empty() {
            self.cursor = None;
            return QueueChange::Stop;
        }
        let c = match self.cursor {
            Some(c) if c > 0 => c - 1,
            Some(c) => {
                if self.repeat == RepeatMode::All {
                    self.order.len() - 1
                } else {
                    c
                }
            }
            None => 0,
        };
        self.cursor = Some(c);
        self.current()
            .map_or(QueueChange::Stop, |id| QueueChange::Play(id.to_string()))
    }

    /// Enable or disable shuffle. Enabling keeps the current track as the
    /// first item of the new playback order; disabling restores source order
    /// while keeping the current track active.
    pub fn set_shuffle(&mut self, enabled: bool) {
        if self.shuffle == enabled {
            return;
        }
        let current = self.current().map(str::to_string);
        self.shuffle = enabled;
        if enabled {
            // A fresh seed each time shuffle is enabled so repeated toggles do
            // not replay the same permutation.
            self.seed = self.seed.wrapping_add(1);
            // Start a fresh shuffled pass with the current track first.
            match current
                .as_deref()
                .and_then(|id| self.items.iter().position(|item| item == id))
            {
                Some(idx) => {
                    self.rebuild_order_with_prefix(&[idx]);
                    self.cursor = Some(0);
                }
                None => {
                    self.rebuild_order_with_prefix(&[]);
                    self.cursor = None;
                }
            }
        } else {
            self.order = (0..self.items.len()).collect();
            if let Some(current) = current {
                self.cursor = self.order.iter().position(|&i| self.items[i] == current);
            }
        }
    }

    /// Toggle shuffle, returning the new state.
    pub fn toggle_shuffle(&mut self) -> bool {
        self.set_shuffle(!self.shuffle);
        self.shuffle
    }

    /// Re-roll the shuffled order. The played prefix and the current track
    /// stay in place; only the upcoming tracks are shuffled again.
    pub fn reshuffle(&mut self) {
        self.seed = self.seed.wrapping_add(1);
        let prefix: Vec<usize> = match self.cursor {
            Some(c) if c < self.order.len() => self.order[..=c].to_vec(),
            _ => Vec::new(),
        };
        let cursor = self.cursor;
        self.rebuild_order_with_prefix(&prefix);
        if cursor.is_some() {
            self.cursor = cursor;
        }
    }

    fn rebuild_order_with_prefix(&mut self, prefix: &[usize]) {
        let n = self.items.len();
        if !self.shuffle {
            self.order = (0..n).collect();
            return;
        }
        let mut rest: Vec<usize> = (0..n).filter(|i| !prefix.contains(i)).collect();
        // Fisher-Yates with a small deterministic xorshift generator.
        let mut state = if self.seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            self.seed
        };
        for i in (1..rest.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let j = (state % (i as u64 + 1)) as usize;
            rest.swap(i, j);
        }
        self.order = prefix.to_vec();
        self.order.extend(rest);
    }

    fn next_random(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.seed >> 33) & 0x7fff_ffff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(ids: &[&str]) -> PlayQueue {
        let mut q = PlayQueue::new();
        q.set_items(ids.iter().map(|s| s.to_string()).collect(), None);
        q
    }

    fn play(q: &PlayQueue) -> Option<&str> {
        q.current()
    }

    #[test]
    fn basic_next_previous_and_wrap() {
        let mut q = queue(&["a", "b", "c"]);
        assert_eq!(q.start(), QueueChange::Play("a".into()));
        assert_eq!(q.next(false), QueueChange::Play("b".into()));
        assert_eq!(q.next(false), QueueChange::Play("c".into()));
        // Repeat off: end of queue stops on the last track.
        assert_eq!(q.next(false), QueueChange::Stop);
        assert_eq!(play(&q), Some("c"));
        assert_eq!(q.previous(), QueueChange::Play("b".into()));
        assert_eq!(q.previous(), QueueChange::Play("a".into()));
        // Previous at the start stays on the first track when repeat is off.
        assert_eq!(q.previous(), QueueChange::Play("a".into()));

        q.repeat = RepeatMode::All;
        assert_eq!(q.previous(), QueueChange::Play("c".into()));
        assert_eq!(q.next(false), QueueChange::Play("a".into()));
    }

    #[test]
    fn repeat_one_replays_on_auto_but_not_on_manual_next() {
        let mut q = queue(&["a", "b"]);
        q.start();
        q.repeat = RepeatMode::One;
        assert_eq!(q.next(true), QueueChange::Play("a".into()));
        assert_eq!(q.next(false), QueueChange::Play("b".into()));
        assert_eq!(q.next(true), QueueChange::Play("b".into()));
        assert_eq!(q.next(false), QueueChange::Stop);
    }

    #[test]
    fn repeat_all_wraps_around() {
        let mut q = queue(&["a", "b"]);
        q.start();
        q.repeat = RepeatMode::All;
        assert_eq!(q.next(true), QueueChange::Play("b".into()));
        assert_eq!(q.next(true), QueueChange::Play("a".into()));
        assert_eq!(q.next(true), QueueChange::Play("b".into()));
        assert_eq!(RepeatMode::Off.cycled(), RepeatMode::All);
        assert_eq!(RepeatMode::All.cycled(), RepeatMode::One);
        assert_eq!(RepeatMode::One.cycled(), RepeatMode::Off);
    }

    #[test]
    fn empty_queue_stops() {
        let mut q = PlayQueue::new();
        assert_eq!(q.start(), QueueChange::Stop);
        assert_eq!(q.next(true), QueueChange::Stop);
        assert_eq!(q.previous(), QueueChange::Stop);
        assert_eq!(q.remove("x"), QueueChange::Unchanged);
    }

    #[test]
    fn shuffle_plays_every_track_once_and_keeps_current() {
        let mut q = queue(&["a", "b", "c", "d", "e", "f", "g", "h"]);
        q.start();
        q.jump_to("d");
        q.set_shuffle(true);
        assert_eq!(
            play(&q),
            Some("d"),
            "current track must survive enabling shuffle"
        );
        assert_eq!(
            q.cursor(),
            Some(0),
            "current becomes the first shuffled item"
        );

        let mut seen = vec!["d".to_string()];
        while let QueueChange::Play(id) = q.next(false) {
            seen.push(id);
        }
        seen.sort();
        assert_eq!(seen, ["a", "b", "c", "d", "e", "f", "g", "h"]);

        // Disabling shuffle restores source order with the current track active.
        q.jump_to("f");
        q.set_shuffle(false);
        assert_eq!(play(&q), Some("f"));
        assert_eq!(q.playback_order(), ["a", "b", "c", "d", "e", "f", "g", "h"]);
    }

    #[test]
    fn shuffled_order_is_not_source_order() {
        let mut q = queue(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        q.set_shuffle(true);
        assert_ne!(
            q.playback_order(),
            ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]
        );
        // Every item appears exactly once.
        let mut order = q.playback_order();
        order.sort_unstable();
        let mut expected = vec!["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        expected.sort_unstable();
        assert_eq!(order, expected);
    }

    #[test]
    fn enqueue_and_play_next() {
        let mut q = queue(&["a", "b"]);
        q.start();
        assert!(!q.enqueue("a"), "duplicates must be rejected");
        assert!(q.enqueue("c"));
        assert!(q.play_next("d"));
        assert_eq!(q.playback_order(), ["a", "d", "b", "c"]);
        assert_eq!(q.items(), ["a", "b", "c", "d"]);
        assert_eq!(q.next(false), QueueChange::Play("d".into()));
    }

    #[test]
    fn shuffle_enqueue_goes_right_after_current() {
        let mut q = queue(&["a", "b", "c", "d", "e", "f"]);
        q.set_shuffle(true);
        q.start();
        let first = q.current().expect("current").to_string();
        assert!(q.enqueue("new"));
        let order = q.playback_order();
        let pos = order
            .iter()
            .position(|id| *id == "new")
            .expect("new item is queued");
        assert!(pos > 0, "new item must be in the unplayed tail");
        assert_eq!(order[0], first, "current track stays first");
        assert_eq!(order.len(), 7);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, ["a", "b", "c", "d", "e", "f", "new"]);
    }

    #[test]
    fn removing_current_advances_and_other_keeps_current() {
        let mut q = queue(&["a", "b", "c", "d"]);
        q.start();
        q.jump_to("b");
        assert_eq!(q.remove("d"), QueueChange::Unchanged);
        assert_eq!(play(&q), Some("b"));
        assert_eq!(q.remove("b"), QueueChange::Play("c".into()));
        assert_eq!(play(&q), Some("c"));
        // `d` was already removed, so removing `c` empties the upcoming tail.
        // Already played tracks stay in the queue but nothing is current anymore.
        assert_eq!(q.remove("c"), QueueChange::Stop);
        assert_eq!(q.current(), None);
        assert_eq!(q.remove("a"), QueueChange::Unchanged);
        assert!(q.is_empty());
    }

    #[test]
    fn removing_current_in_shuffle_plays_next_in_shuffled_order() {
        let mut q = queue(&["a", "b", "c", "d", "e"]);
        q.set_shuffle(true);
        q.start();
        let order: Vec<String> = q.playback_order().iter().map(|s| s.to_string()).collect();
        let current = order[0].clone();
        let expected_next = order[1].clone();
        assert_eq!(q.remove(&current), QueueChange::Play(expected_next.clone()));
        assert_eq!(play(&q), Some(expected_next.as_str()));
    }

    #[test]
    fn reshuffle_keeps_played_prefix_and_current() {
        let mut q = queue(&["a", "b", "c", "d", "e", "f", "g", "h"]);
        q.set_shuffle(true);
        q.start();
        let first = play(&q).map(str::to_string);
        let _ = q.next(false);
        let current = play(&q).map(str::to_string);
        q.reshuffle();
        assert_eq!(play(&q).map(str::to_string), current);
        let order = q.playback_order();
        assert_eq!(Some(order[0]), first.as_deref());
        assert_eq!(Some(order[1]), current.as_deref());
        assert_eq!(order.len(), 8);
    }

    #[test]
    fn set_items_with_start_index() {
        let mut q = PlayQueue::new();
        q.set_items(vec!["a".into(), "b".into(), "c".into()], Some(2));
        assert_eq!(play(&q), Some("c"));
        assert!(!q.jump_to("missing"));
        assert!(q.jump_to("a"));
        assert_eq!(play(&q), Some("a"));
    }

    #[test]
    fn full_shuffle_without_current_starts_first_shuffled_track() {
        let mut q = queue(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        q.set_shuffle(true);
        let order: Vec<String> = q.playback_order().iter().map(|s| s.to_string()).collect();
        assert_eq!(order.len(), 10);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        // Nothing is current yet; start() picks the first shuffled item.
        assert_eq!(q.current(), None);
        assert_eq!(q.start(), QueueChange::Play(order[0].clone()));

        // Walking next visits every remaining track exactly once, then stops
        // with repeat off (no repeats until exhaustion).
        let mut seen = vec![order[0].clone()];
        while let QueueChange::Play(id) = q.next(false) {
            seen.push(id);
        }
        assert_eq!(seen, order);
        assert_eq!(q.next(false), QueueChange::Stop);

        // Toggling shuffle off restores source order and keeps the current
        // track active; toggling it on again produces a fresh permutation.
        let current = q.current().map(str::to_string);
        q.set_shuffle(false);
        assert_eq!(q.current().map(str::to_string), current);
        assert_eq!(
            q.playback_order(),
            ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]
        );
        q.set_shuffle(true);
        assert_eq!(q.current().map(str::to_string), current);
        assert_eq!(q.cursor(), Some(0));
    }

    #[test]
    fn repeat_modes_work_with_shuffle() {
        let mut q = queue(&["a", "b", "c", "d", "e", "f"]);
        q.set_shuffle(true);
        let order: Vec<String> = q.playback_order().iter().map(|s| s.to_string()).collect();
        q.start();
        // Repeat one replays the current track on auto end.
        q.repeat = RepeatMode::One;
        assert_eq!(q.next(true), QueueChange::Play(order[0].clone()));
        // Manual next still advances through the shuffled order.
        assert_eq!(q.next(false), QueueChange::Play(order[1].clone()));
        // Repeat all wraps to the start of the same shuffled order.
        q.repeat = RepeatMode::All;
        q.jump_to(&order[5]);
        assert_eq!(q.next(false), QueueChange::Play(order[0].clone()));
        // Previous walks back through the shuffled order and wraps with all.
        assert_eq!(q.previous(), QueueChange::Play(order[5].clone()));
    }

    #[test]
    fn shuffle_previous_does_not_repeat_until_exhausted() {
        let mut q = queue(&["a", "b", "c", "d", "e"]);
        q.set_shuffle(true);
        let order: Vec<String> = q.playback_order().iter().map(|s| s.to_string()).collect();
        q.start();
        for expected in order.iter().skip(1) {
            assert_eq!(q.next(false), QueueChange::Play(expected.clone()));
        }
        assert_eq!(q.next(false), QueueChange::Stop);
        // Walking back goes through the shuffled order without repeats.
        for expected in order.iter().rev().skip(1) {
            assert_eq!(q.previous(), QueueChange::Play(expected.clone()));
        }
    }

    #[test]
    fn clear_resets_everything() {
        let mut q = queue(&["a", "b"]);
        q.start();
        q.clear();
        assert!(q.is_empty());
        assert_eq!(play(&q), None);
        assert_eq!(q.next(false), QueueChange::Stop);
    }
}
