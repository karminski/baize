use crate::types::{DeletedFileInfo, ScanResult};
use crate::{CoreError, Result};
use baize_ntfs::CarvedVolume;
use std::path::Path;

pub fn scan_carved_files(image_path: impl AsRef<Path>) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    if !image_path.exists() {
        return Err(CoreError::ImageNotFound(image_path.display().to_string()));
    }

    let volume = CarvedVolume::open_carve(image_path)?;
    let (entries, stats, warnings) = volume.scan_files()?;

    let files: Vec<DeletedFileInfo> = entries
        .into_iter()
        .map(|e| DeletedFileInfo {
            mft_index: e.mft_index,
            disk_offset: Some(e.disk_offset),
            path: e.path,
            file_name: e.file_name,
            size: e.size,
            recoverable: true,
            reason: None,
            modified: e.modified,
            path_confidence: Some(e.path_confidence),
            output_layout: Some(e.output_layout),
            flat_reason: e.flat_reason,
            integrity: Some("unknown".into()),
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

    let recoverable_count = files.len();

    Ok(ScanResult {
        image: image_path.display().to_string(),
        layer: 2,
        warnings,
        tree_stats: Some(stats),
        carve_stats: None,
        deleted_count: files.len(),
        recoverable_count,
        files,
    })
}
