use crate::source::ensure_source_accessible;
use crate::types::{
    is_recoverable_layer1, recoverability_reason_layer1, DeletedFileInfo, ScanResult,
};
use crate::Result;
use baize_ntfs::NtfsVolume;
use std::path::Path;

pub fn scan_deleted_files(image_path: impl AsRef<Path>) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    ensure_source_accessible(image_path)?;

    let mut volume = NtfsVolume::open_image(image_path)?;
    let deleted = volume.scan_deleted()?;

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
            llm_suggested_path: None,
            llm_path_confidence: None,
            llm_path_reason: None,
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
        triage_summary: None,
        disk_layout: None,
    })
}
