use crate::types::{
    is_recoverable_layer1, recoverability_reason_layer1, DeletedFileInfo, RecoverResult,
    RecoveredFile,
};
use crate::{CoreError, Result};
use baize_ntfs::NtfsVolume;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub fn recover_files(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
) -> Result<RecoverResult> {
    let image_path = image_path.as_ref();
    if !image_path.exists() {
        return Err(CoreError::ImageNotFound(image_path.display().to_string()));
    }

    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir).map_err(|e| CoreError::Recover(e.to_string()))?;

    let mut volume = NtfsVolume::open_image(image_path)?;
    let deleted = volume.scan_deleted()?;

    let mut recovered = Vec::new();
    let mut skipped = Vec::new();

    for entry in deleted {
        let info = DeletedFileInfo {
            mft_index: entry.mft_index,
            disk_offset: None,
            path: entry.path.clone(),
            file_name: entry.file_name.clone(),
            size: entry.size,
            recoverable: is_recoverable_layer1(entry.recoverability),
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
        };

        if !info.recoverable {
            skipped.push(info);
            continue;
        }

        if let Some(ids) = mft_ids {
            if !ids.contains(&entry.mft_index) {
                continue;
            }
        }

        let data = volume
            .read_file_data(entry.mft_index)
            .map_err(|e| CoreError::Recover(e.to_string()))?;

        let output_path = output_path_for(output_dir, &entry.path, entry.mft_index);
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::Recover(e.to_string()))?;
        }
        fs::write(&output_path, &data).map_err(|e| CoreError::Recover(e.to_string()))?;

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
    })
}

fn output_path_for(output_dir: &Path, logical_path: &str, mft_index: u64) -> PathBuf {
    let trimmed = logical_path.trim_start_matches('\\').replace('\\', "/");
    if trimmed.is_empty() || trimmed.starts_with("?/") {
        return output_dir.join(format!("mft_{mft_index}.bin"));
    }
    output_dir.join(trimmed)
}
