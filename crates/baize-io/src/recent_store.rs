use crate::volumes::{discover_images_in_user_folders, validate_image_path, ImageInfo};
use crate::{IoError, Result};
use crate::source::is_windows_volume_path;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RECENT_STORE_CAP: usize = 50;

const STORE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RecentStoreFile {
    version: u32,
    entries: Vec<RecentEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct RecentEntry {
    path: String,
    size_bytes: u64,
    last_used_at_ms: u64,
}

impl Default for RecentStoreFile {
    fn default() -> Self {
        Self {
            version: STORE_VERSION,
            entries: Vec::new(),
        }
    }
}

static STORE_MUTEX: Mutex<()> = Mutex::new(());

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Override path for tests (`BAIZE_RECENT_STORE_PATH`).
pub fn store_file_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("BAIZE_RECENT_STORE_PATH") {
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    user_home().map(|h| h.join(".baize").join("recent-images.json"))
}

fn canonical_storage_path(path: &str) -> String {
    let p = Path::new(path);
    if let Ok(c) = std::fs::canonicalize(p) {
        return c.display().to_string();
    }
    path.to_string()
}

fn load_file(path: &Path) -> RecentStoreFile {
    let Ok(data) = std::fs::read_to_string(path) else {
        return RecentStoreFile::default();
    };
    serde_json::from_str(&data).unwrap_or_else(|e| {
        tracing::warn!(path = %path.display(), error = %e, "recent store corrupt, resetting");
        RecentStoreFile::default()
    })
}

fn save_file(path: &Path, store: &RecentStoreFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(IoError::Io)?;
    }
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| IoError::InvalidSourcePath(format!("recent store serialize: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp).map_err(IoError::Io)?;
        f.write_all(json.as_bytes()).map_err(IoError::Io)?;
        f.sync_all().map_err(IoError::Io)?;
    }
    if path.exists() {
        std::fs::remove_file(path).ok();
    }
    std::fs::rename(&tmp, path).map_err(IoError::Io)?;
    Ok(())
}

fn with_store_mut<R>(f: impl FnOnce(&mut RecentStoreFile) -> R) -> Result<R> {
    let path = store_file_path().ok_or_else(|| {
        IoError::InvalidSourcePath("no home directory for recent store".into())
    })?;
    let _guard = STORE_MUTEX.lock().map_err(|_| IoError::Io(std::io::Error::other("lock")))?;
    let mut store = load_file(&path);
    let out = f(&mut store);
    save_file(&path, &store)?;
    Ok(out)
}

/// Record an image file opened via `set_target` (skips live volumes).
pub fn record_recent_image(open_path: &str) -> Result<()> {
    let path = Path::new(open_path.trim());
    if path.as_os_str().is_empty() || is_windows_volume_path(path) {
        return Ok(());
    }
    let trimmed = open_path.trim();
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        return Ok(());
    }
    if store_file_path().is_none() {
        return Ok(());
    }

    let info = validate_image_path(path)?;
    let key = canonical_storage_path(&info.path);
    let now = now_ms();
    let path_for_log = key.clone();

    if let Err(e) = with_store_mut(|store| {
        if let Some(idx) = store.entries.iter().position(|e| e.path == key) {
            let mut entry = store.entries.remove(idx);
            entry.size_bytes = info.size_bytes;
            entry.last_used_at_ms = now;
            store.entries.insert(0, entry);
        } else {
            store.entries.insert(
                0,
                RecentEntry {
                    path: key,
                    size_bytes: info.size_bytes,
                    last_used_at_ms: now,
                },
            );
        }
        store.entries.truncate(RECENT_STORE_CAP);
        store.version = STORE_VERSION;
    }) {
        tracing::warn!(error = %e, path = %path_for_log, "failed to persist recent image");
    }
    Ok(())
}

fn prune_missing(store: &mut RecentStoreFile) -> bool {
    let before = store.entries.len();
    store.entries.retain(|e| {
        Path::new(&e.path).is_file()
            && std::fs::metadata(&e.path)
                .map(|m| m.len() > 0)
                .unwrap_or(false)
    });
    before != store.entries.len()
}

/// Load persisted history, newest first, up to `max` entries.
pub fn list_recent_from_store(max: usize) -> Vec<ImageInfo> {
    let Some(path) = store_file_path() else {
        return Vec::new();
    };
    let Ok(_guard) = STORE_MUTEX.lock() else {
        return Vec::new();
    };
    let mut store = load_file(&path);
    if prune_missing(&mut store) {
        let _ = save_file(&path, &store);
    }

    let mut out: Vec<ImageInfo> = store
        .entries
        .iter()
        .map(|e| ImageInfo {
            path: e.path.clone(),
            size_bytes: e.size_bytes,
            last_used_at_ms: Some(e.last_used_at_ms),
        })
        .collect();
    out.sort_by(|a, b| b.last_used_at_ms.cmp(&a.last_used_at_ms));
    out.truncate(max);
    out
}

/// History first, then folder discovery to fill remaining slots.
pub fn list_recent_images_merged(max: usize) -> Vec<ImageInfo> {
    let mut out = list_recent_from_store(max);
    if out.len() >= max {
        return out;
    }

    let mut seen: std::collections::HashSet<String> = out
        .iter()
        .map(|i| canonical_storage_path(&i.path))
        .collect();

    let remaining = max - out.len();
    for mut discovered in discover_images_in_user_folders(remaining + seen.len()) {
        let key = canonical_storage_path(&discovered.path);
        if !seen.insert(key) {
            continue;
        }
        discovered.last_used_at_ms = None;
        out.push(discovered);
        if out.len() >= max {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};
    use tempfile::TempDir;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    struct EnvGuard {
        _lock: MutexGuard<'static, ()>,
        prev: Option<String>,
        _dir: TempDir,
    }

    impl EnvGuard {
        fn new() -> Self {
            let lock = TEST_LOCK.lock().unwrap();
            let prev = std::env::var("BAIZE_RECENT_STORE_PATH").ok();
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("recent-images.json");
            std::env::set_var("BAIZE_RECENT_STORE_PATH", path);
            Self {
                _lock: lock,
                prev,
                _dir: dir,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.prev {
                Some(p) => std::env::set_var("BAIZE_RECENT_STORE_PATH", p),
                None => std::env::remove_var("BAIZE_RECENT_STORE_PATH"),
            }
        }
    }

    #[test]
    fn record_dedup_and_order() {
        let _g = EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("a.img");
        std::fs::write(&img, b"x").unwrap();

        let p = img.display().to_string();
        record_recent_image(&p).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        record_recent_image(&p).unwrap();

        let list = list_recent_from_store(10);
        assert_eq!(list.len(), 1);
        assert!(list[0].last_used_at_ms.is_some());
    }

    #[test]
    fn skips_volume_paths() {
        let _g = EnvGuard::new();
        assert!(record_recent_image("C:").is_ok());
        assert_eq!(list_recent_from_store(10).len(), 0);
    }

    #[test]
    fn merged_list_prefers_history() {
        let _g = EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("hist.img");
        std::fs::write(&img, b"abc").unwrap();
        record_recent_image(&img.display().to_string()).unwrap();

        let list = list_recent_images_merged(10);
        assert!(!list.is_empty());
        assert_eq!(list[0].path, img.canonicalize().unwrap().display().to_string());
        assert!(list[0].last_used_at_ms.is_some());
    }

    #[test]
    fn prune_missing_files() {
        let _g = EnvGuard::new();
        let path = store_file_path().unwrap();
        let store = RecentStoreFile {
            version: 1,
            entries: vec![RecentEntry {
                path: "Z:\\nonexistent\\missing.img".into(),
                size_bytes: 1,
                last_used_at_ms: 1,
            }],
        };
        save_file(&path, &store).unwrap();
        assert!(list_recent_from_store(10).is_empty());
    }
}
