use crate::source::ensure_source_accessible;
use crate::types::{
    is_recoverable_layer1, recoverability_reason_layer1, DeletedFileInfo, RecoverResult,
    RecoveredFile,
};
use crate::{CoreError, Result, ScanProgress};
use baize_ntfs::NtfsVolume;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub fn recover_files(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
    progress: Option<&dyn ScanProgress>,
) -> Result<RecoverResult> {
    let image_path = image_path.as_ref();
    ensure_source_accessible(image_path)?;

    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir).map_err(|e| CoreError::Recover(e.to_string()))?;

    let mut volume = NtfsVolume::open_image(image_path)?;
    let deleted = volume.scan_deleted()?;

    let mut skipped = Vec::new();
    let mut to_recover = Vec::new();
    for entry in deleted {
        if !is_recoverable_layer1(entry.recoverability) {
            skipped.push(DeletedFileInfo {
                mft_index: entry.mft_index,
                disk_offset: None,
                path: entry.path.clone(),
                file_name: entry.file_name.clone(),
                size: entry.size,
                recoverable: false,
                reason: recoverability_reason_layer1(entry.recoverability),
                modified: entry.modified,
                path_confidence: None,
                output_layout: None,
                flat_reason: None,
                integrity: None,
                carve_id: None,
                file_type: None,
                corrected_file_type: None,
                corrected_extension: None,
                quality_score: None,
                quality_reason: None,
                source: None,
                llm_summary: None,
                llm_renamed: None,
                llm_suggested_path: None,
                llm_path_confidence: None,
                llm_path_reason: None,
            });
            continue;
        }
        if let Some(ids) = mft_ids {
            if !ids.contains(&entry.mft_index) {
                continue;
            }
        }
        to_recover.push(entry);
    }

    let total_bytes = to_recover.iter().map(|e| e.size.max(1)).sum::<u64>().max(1);
    if let Some(p) = progress {
        p.on_bytes(0, total_bytes);
    }

    let mut recovered = Vec::new();
    let mut bytes_done = 0u64;

    for entry in to_recover {
        let data = volume
            .read_file_data(entry.mft_index)
            .map_err(|e| CoreError::Recover(e.to_string()))?;

        let output_path = output_path_for(output_dir, &entry.path, entry.mft_index);
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::Recover(e.to_string()))?;
        }
        fs::write(&output_path, &data).map_err(|e| CoreError::Recover(e.to_string()))?;

        bytes_done = bytes_done.saturating_add(data.len() as u64);
        if let Some(p) = progress {
            p.on_bytes(bytes_done.min(total_bytes), total_bytes);
        }

        let sha256 = hex::encode(Sha256::digest(&data));

        recovered.push(RecoveredFile {
            mft_index: entry.mft_index,
            disk_offset: None,
            path: entry.path,
            output_path: output_path.display().to_string(),
            size: data.len() as u64,
            sha256,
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
        });
    }

    Ok(RecoverResult {
        image: image_path.display().to_string(),
        output_dir: output_dir.display().to_string(),
        layer: 1,
        warnings: Vec::new(),
        tree_recovered: recovered.len(),
        flat_recovered: 0,
        recovered,
        skipped,
        llm_report_path: None,
        llm_renamed: None,
        llm_repaired: None,
        dedupe_summary: None,
        triage_summary: None,
    })
}

fn output_path_for(output_dir: &Path, logical_path: &str, mft_index: u64) -> PathBuf {
    let trimmed = logical_path.trim_start_matches('\\').replace('\\', "/");
    if trimmed.is_empty() || trimmed.starts_with("?/") {
        return output_dir.join(format!("mft_{mft_index}.bin"));
    }
    output_dir.join(trimmed)
}
