use std::path::{Path, PathBuf};

use serde::{de::DeserializeOwned, Serialize};

use crate::CoreError;

/// Read and deserialize a JSON file, attaching the path to any error.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, CoreError> {
    let bytes = std::fs::read(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| CoreError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// Serialize `value` as pretty JSON and atomically replace `path`.
///
/// The data is first written to a sibling temporary file and then renamed, so a
/// crash or power loss can never leave a half-written library index or user
/// profile behind.
pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }

    let json = serde_json::to_vec_pretty(value).map_err(|source| CoreError::Json {
        path: path.to_path_buf(),
        source,
    })?;

    let tmp = temp_sibling(path);
    std::fs::write(&tmp, &json).map_err(|source| CoreError::Io {
        path: tmp.clone(),
        source,
    })?;

    if let Err(source) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(CoreError::Io {
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(())
}

fn temp_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "minispot".into());
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("minispot-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("data.json");

        write_json_atomic(&path, &vec![1, 2, 3]).expect("first write");
        write_json_atomic(&path, &vec![4, 5]).expect("second write");

        let read: Vec<i32> = read_json(&path).expect("read back");
        assert_eq!(read, vec![4, 5]);
        assert!(!dir.join("nested").join("data.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
