//! Track categories produced by the AI and stored in `library/categories.json`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{storage, CoreError};

/// Per-track category assignment as returned by the LLM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Category {
    pub track_id: String,
    #[serde(default)]
    pub categories: Vec<String>,
}

/// A named group of tracks shown in the "Категории" screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryGroup {
    /// Full category label, e.g. `жанр: Rock`.
    pub name: String,
    /// Prefix before the colon: `жанр`, `настроение`, `язык`, `эпоха` or
    /// `другое`.
    pub kind: String,
    pub track_ids: Vec<String>,
}

/// Persistent category store (`library/categories.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategoriesStore {
    pub version: u32,
    pub updated_at: i64,
    /// track id -> category labels.
    pub assignments: BTreeMap<String, Vec<String>>,
}

impl Default for CategoriesStore {
    fn default() -> Self {
        Self {
            version: 1,
            updated_at: 0,
            assignments: BTreeMap::new(),
        }
    }
}

impl CategoriesStore {
    pub fn load(path: &Path) -> Result<Self, CoreError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut store: Self = storage::read_json(path)?;
        store.sanitize();
        Ok(store)
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        storage::write_json_atomic(path, self)
    }

    pub fn sanitize(&mut self) {
        for categories in self.assignments.values_mut() {
            categories.retain(|c| !c.trim().is_empty());
            categories.sort();
            categories.dedup();
        }
        self.assignments.retain(|_, cats| !cats.is_empty());
    }

    pub fn get(&self, track_id: &str) -> &[String] {
        self.assignments
            .get(track_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Replace the categories of one track. Empty lists remove the entry.
    pub fn set(&mut self, track_id: &str, categories: Vec<String>, now: i64) {
        let mut cleaned: Vec<String> = categories
            .into_iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        cleaned.sort();
        cleaned.dedup();
        if cleaned.is_empty() {
            self.assignments.remove(track_id);
        } else {
            self.assignments.insert(track_id.to_string(), cleaned);
        }
        self.updated_at = now;
    }

    pub fn clear(&mut self) {
        self.assignments.clear();
        self.updated_at = 0;
    }

    /// Drop assignments for tracks that no longer exist in the library.
    pub fn retain_existing(&mut self, exists: impl Fn(&str) -> bool) -> usize {
        let before = self.assignments.len();
        self.assignments.retain(|id, _| exists(id));
        before - self.assignments.len()
    }

    /// Group all assignments by category label, sorted by kind then name.
    pub fn groups(&self) -> Vec<CategoryGroup> {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (track_id, categories) in &self.assignments {
            for category in categories {
                map.entry(category.clone())
                    .or_default()
                    .push(track_id.clone());
            }
        }
        let mut groups: Vec<CategoryGroup> = map
            .into_iter()
            .map(|(name, mut track_ids)| {
                track_ids.sort();
                track_ids.dedup();
                let kind = category_kind(&name).to_string();
                CategoryGroup {
                    name,
                    kind,
                    track_ids,
                }
            })
            .collect();
        groups.sort_by(|a, b| {
            category_kind_rank(&a.kind)
                .cmp(&category_kind_rank(&b.kind))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        groups
    }
}

/// Extract the kind prefix (`жанр`, `настроение`, `язык`, `эпоха`) or
/// `другое` from a category label.
pub fn category_kind(label: &str) -> &str {
    let trimmed = label.trim();
    if let Some((prefix, _)) = trimmed.split_once(':') {
        let prefix = prefix.trim().to_lowercase();
        match prefix.as_str() {
            "жанр" | "genre" => return "жанр",
            "настроение" | "mood" => return "настроение",
            "язык" | "language" => return "язык",
            "эпоха" | "era" => return "эпоха",
            _ => {}
        }
    }
    "другое"
}

fn category_kind_rank(kind: &str) -> u8 {
    match kind {
        "жанр" => 0,
        "настроение" => 1,
        "язык" => 2,
        "эпоха" => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_clear_and_groups() {
        let mut store = CategoriesStore::default();
        store.set(
            "t1",
            vec![
                "жанр: Rock".into(),
                "настроение: Energy".into(),
                "  ".into(),
            ],
            10,
        );
        store.set("t2", vec!["жанр: Rock".into(), "язык: RU".into()], 11);
        store.set("t3", vec![], 12);
        assert_eq!(store.get("t1"), ["жанр: Rock", "настроение: Energy"]);
        assert!(store.get("t3").is_empty());
        assert_eq!(store.updated_at, 12);

        let groups = store.groups();
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].name, "жанр: Rock");
        assert_eq!(groups[0].kind, "жанр");
        assert_eq!(groups[0].track_ids, ["t1", "t2"]);
        assert_eq!(groups[1].kind, "настроение");
        assert_eq!(groups[2].kind, "язык");

        let removed = store.retain_existing(|id| id != "t2");
        assert_eq!(removed, 1);
        assert_eq!(store.groups()[0].track_ids, ["t1"]);
        store.clear();
        assert!(store.assignments.is_empty());
    }

    #[test]
    fn kind_prefixes_are_recognized() {
        assert_eq!(category_kind("жанр: Pop"), "жанр");
        assert_eq!(category_kind("Genre: Pop"), "жанр");
        assert_eq!(category_kind("mood: Chill"), "настроение");
        assert_eq!(category_kind("язык: EN"), "язык");
        assert_eq!(category_kind("эпоха: 90-е"), "эпоха");
        assert_eq!(category_kind("Custom"), "другое");
    }

    #[test]
    fn json_roundtrip_and_missing_file() {
        let dir = std::env::temp_dir().join(format!("minispot-cats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("categories.json");
        let empty = CategoriesStore::load(&path).expect("missing is empty");
        assert!(empty.assignments.is_empty());
        let mut store = CategoriesStore::default();
        store.set("t1", vec!["жанр: Jazz".into()], 5);
        store.save(&path).expect("save");
        let loaded = CategoriesStore::load(&path).expect("load");
        assert_eq!(loaded, store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
