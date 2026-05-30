use crate::types::{RecoverResult, RecoveredFile};
use crate::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MANIFEST_FILENAME: &str = "recover-manifest.json";
pub const DEFAULT_MAX_SESSIONS: usize = 30;
pub const DEFAULT_MAX_FILES_PER_SESSION: usize = 200;

const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryManifest {
    pub version: u32,
    pub completed_at_ms: u64,
    pub source_image: String,
    pub layer: u8,
    pub output_dir: String,
    pub recovered_count: usize,
    pub total_bytes: u64,
    pub files: Vec<RecoveryManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryManifestFile {
    pub logical_path: String,
    pub output_path: String,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_layer: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverySessionSummary {
    pub session_dir_name: String,
    pub output_dir: String,
    pub completed_at_ms: u64,
    pub source_image: String,
    pub layer: u8,
    pub file_count: usize,
    pub total_bytes: u64,
    pub files: Vec<RecoveryFileSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryFileSummary {
    pub logical_path: String,
    pub output_path: String,
    pub size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_layer: Option<u8>,
}

impl RecoveryManifest {
    pub fn from_recover_result(result: &RecoverResult, completed_at_ms: u64) -> Self {
        let files: Vec<RecoveryManifestFile> = result
            .recovered
            .iter()
            .map(file_from_recovered)
            .collect();
        let total_bytes = files.iter().map(|f| f.size_bytes).sum();
        Self {
            version: MANIFEST_VERSION,
            completed_at_ms,
            source_image: result.image.clone(),
            layer: result.layer,
            output_dir: result.output_dir.clone(),
            recovered_count: files.len(),
            total_bytes,
            files,
        }
    }

    pub fn to_session_summary(&self, session_dir_name: String) -> RecoverySessionSummary {
        let (files, file_count, total_bytes) = filter_existing_files(&self.files);
        RecoverySessionSummary {
            session_dir_name,
            output_dir: self.output_dir.clone(),
            completed_at_ms: self.completed_at_ms,
            source_image: self.source_image.clone(),
            layer: self.layer,
            file_count,
            total_bytes,
            files,
        }
    }
}

fn file_from_recovered(f: &RecoveredFile) -> RecoveryManifestFile {
    RecoveryManifestFile {
        logical_path: f.path.clone(),
        output_path: f.output_path.clone(),
        size_bytes: f.size,
        sha256: f.sha256.clone(),
        source_layer: f.source_layer,
    }
}

fn filter_existing_files(
    files: &[RecoveryManifestFile],
) -> (Vec<RecoveryFileSummary>, usize, u64) {
    let mut out = Vec::new();
    let mut total = 0u64;
    for f in files {
        let p = Path::new(&f.output_path);
        if !p.is_file() {
            continue;
        }
        if let Ok(meta) = std::fs::metadata(p) {
            if meta.len() == 0 {
                continue;
            }
        }
        total = total.saturating_add(f.size_bytes);
        out.push(RecoveryFileSummary {
            logical_path: f.logical_path.clone(),
            output_path: f.output_path.clone(),
            size_bytes: f.size_bytes,
            source_layer: f.source_layer,
        });
    }
    let count = out.len();
    (out, count, total)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn manifest_path(output_dir: &Path) -> PathBuf {
    output_dir.join(MANIFEST_FILENAME)
}

pub fn write_recovery_manifest(
    result: &RecoverResult,
    completed_at_ms: u64,
) -> Result<PathBuf> {
    let output_dir = PathBuf::from(&result.output_dir);
    std::fs::create_dir_all(&output_dir)
        .map_err(|e| CoreError::Recover(e.to_string()))?;
    let manifest = RecoveryManifest::from_recover_result(result, completed_at_ms);
    let path = manifest_path(&output_dir);
    let json = serde_json::to_string_pretty(&manifest)?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| CoreError::Recover(e.to_string()))?;
        f.write_all(json.as_bytes())
            .map_err(|e| CoreError::Recover(e.to_string()))?;
        f.sync_all()
            .map_err(|e| CoreError::Recover(e.to_string()))?;
    }
    if path.exists() {
        std::fs::remove_file(&path).ok();
    }
    std::fs::rename(&tmp, &path)
        .map_err(|e| CoreError::Recover(e.to_string()))?;
    Ok(path)
}

pub fn read_recovery_manifest(session_dir: &Path) -> Option<RecoveryManifest> {
    let path = manifest_path(session_dir);
    let data = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&data).ok()
}

pub fn list_recovery_history(max_sessions: usize) -> Vec<RecoverySessionSummary> {
    list_recovery_history_with_limits(max_sessions, DEFAULT_MAX_FILES_PER_SESSION)
}

pub fn list_recovery_history_with_limits(
    max_sessions: usize,
    max_files_per_session: usize,
) -> Vec<RecoverySessionSummary> {
    let base = baize_io::recover_output_base_path();
    if !base.is_dir() {
        return Vec::new();
    }

    let Ok(entries) = std::fs::read_dir(&base) else {
        return Vec::new();
    };

    let mut manifests: Vec<(String, RecoveryManifest)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("session-") {
            continue;
        }
        let Some(manifest) = read_recovery_manifest(&path) else {
            continue;
        };
        manifests.push((name, manifest));
    }

    manifests.sort_by(|a, b| b.1.completed_at_ms.cmp(&a.1.completed_at_ms));

    manifests
        .into_iter()
        .take(max_sessions)
        .filter_map(|(session_dir_name, manifest)| {
            let mut summary = manifest.to_session_summary(session_dir_name);
            if summary.file_count == 0 {
                return None;
            }
            if summary.files.len() > max_files_per_session {
                summary.files.truncate(max_files_per_session);
                summary.file_count = summary.files.len();
                summary.total_bytes = summary.files.iter().map(|f| f.size_bytes).sum();
            }
            Some(summary)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RecoveredFile;
    use std::sync::{Mutex, MutexGuard};
    use tempfile::TempDir;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    struct EnvGuard {
        _lock: MutexGuard<'static, ()>,
        prev: Option<String>,
        _dir: TempDir,
    }

    impl EnvGuard {
        fn new(base: &Path) -> Self {
            let lock = TEST_LOCK.lock().unwrap();
            let prev = std::env::var("BAIZE_RECOVER_BASE").ok();
            std::env::set_var("BAIZE_RECOVER_BASE", base);
            Self {
                _lock: lock,
                prev,
                _dir: TempDir::new().unwrap(),
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.prev {
                Some(p) => std::env::set_var("BAIZE_RECOVER_BASE", p),
                None => std::env::remove_var("BAIZE_RECOVER_BASE"),
            }
        }
    }

    fn sample_result(output_dir: &Path, out_file: &Path) -> RecoverResult {
        RecoverResult {
            image: "X:/test.img".into(),
            output_dir: output_dir.display().to_string(),
            layer: 1,
            warnings: vec![],
            tree_recovered: 1,
            flat_recovered: 0,
            recovered: vec![RecoveredFile {
                mft_index: 1,
                disk_offset: None,
                path: "\\docs\\a.txt".into(),
                output_path: out_file.display().to_string(),
                size: 4,
                sha256: "ab".into(),
                path_confidence: None,
                output_layout: None,
                file_type: None,
                corrected_file_type: None,
                corrected_extension: None,
                quality_score: None,
                quality_reason: None,
                source: None,
                llm_summary: None,
                llm_suggested_path: None,
                llm_path_confidence: None,
                llm_path_reason: None,
                source_layer: Some(1),
                duplicate_of: None,
                selected_as_best: None,
                selection_reason: None,
            }],
            skipped: vec![],
            llm_report_path: None,
            llm_renamed: None,
            llm_repaired: None,
            dedupe_summary: None,
            triage_summary: None,
        }
    }

    #[test]
    fn write_and_read_manifest_roundtrip() {
        let root = TempDir::new().unwrap();
        let session = root.path().join("session-20250101-120000");
        std::fs::create_dir_all(&session).unwrap();
        let out_file = session.join("a.txt");
        std::fs::write(&out_file, b"data").unwrap();
        let result = sample_result(&session, &out_file);
        write_recovery_manifest(&result, 1000).unwrap();
        let m = read_recovery_manifest(&session).unwrap();
        assert_eq!(m.completed_at_ms, 1000);
        assert_eq!(m.files.len(), 1);
    }

    #[test]
    fn list_history_sorts_and_filters_missing_files() {
        let root = TempDir::new().unwrap();
        let _g = EnvGuard::new(root.path());

        for (name, ts) in [("session-20250101-100000", 100), ("session-20250101-200000", 200)] {
            let session = root.path().join(name);
            std::fs::create_dir_all(&session).unwrap();
            let out_file = session.join("f.bin");
            std::fs::write(&out_file, b"x").unwrap();
            let result = sample_result(&session, &out_file);
            write_recovery_manifest(&result, ts).unwrap();
        }

        let session_old = root.path().join("session-20250101-100000");
        std::fs::remove_file(session_old.join("f.bin")).unwrap();

        let list = list_recovery_history(10);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].session_dir_name, "session-20250101-200000");

        let no_manifest = root.path().join("session-no-manifest");
        std::fs::create_dir_all(&no_manifest).unwrap();
        let list2 = list_recovery_history(10);
        assert_eq!(list2.len(), 1);
    }
}
