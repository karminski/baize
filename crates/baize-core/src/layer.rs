use crate::layer2::{recover_carved_files, scan_carved_files};
use crate::layer3::{recover_carved_blobs, scan_carved_blobs};
use crate::types::{LlmRecoverOptions, RecoveryLayer, ScanResult};
use crate::{recover_files, CoreError, Result};
use std::path::Path;

pub fn scan_with_layer(image_path: impl AsRef<Path>, layer: RecoveryLayer) -> Result<ScanResult> {
    match layer {
        RecoveryLayer::Layer1 => scan_layer1(image_path),
        RecoveryLayer::Layer2 => scan_carved_files(image_path),
        RecoveryLayer::Layer3 => scan_carved_blobs(image_path),
    }
}

pub fn recover_with_layer(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    layer: RecoveryLayer,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
) -> Result<crate::types::RecoverResult> {
    match layer {
        RecoveryLayer::Layer1 => recover_files(image_path, output_dir, mft_ids),
        RecoveryLayer::Layer2 => recover_carved_files(image_path, output_dir, mft_ids, None),
        RecoveryLayer::Layer3 => recover_carved_blobs(image_path, output_dir, mft_ids, llm),
    }
}

pub fn scan_auto(image_path: impl AsRef<Path>) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    if let Ok(result) = scan_layer1(image_path) {
        if result.recoverable_count > 0 {
            return Ok(result);
        }
    }
    if let Ok(result) = scan_carved_files(image_path) {
        if result.recoverable_count > 0 {
            return Ok(result);
        }
    }
    scan_carved_blobs(image_path)
}

pub fn recover_auto(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
) -> Result<crate::types::RecoverResult> {
    let image_path = image_path.as_ref();
    if let Ok(result) = scan_layer1(image_path) {
        if result.recoverable_count > 0 {
            return recover_files(image_path, output_dir, mft_ids);
        }
    }
    if let Ok(result) = scan_carved_files(image_path) {
        if result.recoverable_count > 0 {
            return recover_carved_files(image_path, output_dir, mft_ids, None);
        }
    }
    recover_carved_blobs(image_path, output_dir, mft_ids, llm)
}

fn scan_layer1(image_path: impl AsRef<Path>) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    if !image_path.exists() {
        return Err(CoreError::ImageNotFound(image_path.display().to_string()));
    }

    let mut volume = baize_ntfs::NtfsVolume::open_image(image_path)?;
    let deleted = volume.scan_deleted()?;

    use crate::types::{is_recoverable_layer1, recoverability_reason_layer1, DeletedFileInfo};

    let files: Vec<DeletedFileInfo> = deleted
        .into_iter()
        .map(|entry| DeletedFileInfo {
            mft_index: entry.mft_index,
            disk_offset: None,
            path: entry.path,
            file_name: entry.file_name,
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
        })
        .collect();

    let recoverable_count = files.iter().filter(|f| f.recoverable).count();

    Ok(ScanResult {
        image: image_path.display().to_string(),
        layer: 1,
        warnings: Vec::new(),
        tree_stats: None,
        carve_stats: None,
        deleted_count: files.len(),
        recoverable_count,
        files,
    })
}
