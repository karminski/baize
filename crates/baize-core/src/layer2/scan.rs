use crate::source::ensure_source_accessible;
use crate::types::{DeletedFileInfo, ScanResult};
use crate::{ScanProgress, Result};
use baize_ntfs::{CarveOptions, CarvedVolume};
use std::path::Path;

pub fn scan_carved_files(image_path: impl AsRef<Path>) -> Result<ScanResult> {
    scan_carved_files_with_options(image_path, CarveOptions::default())
}

pub fn scan_carved_files_with_options(
    image_path: impl AsRef<Path>,
    carve_options: CarveOptions,
) -> Result<ScanResult> {
    scan_carved_files_with_progress(image_path, carve_options, None)
}

pub fn scan_carved_files_with_progress(
    image_path: impl AsRef<Path>,
    carve_options: CarveOptions,
    progress: Option<&dyn ScanProgress>,
) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    ensure_source_accessible(image_path)?;

    let volume =
        CarvedVolume::open_carve_with_options_and_progress(image_path, carve_options, progress)?;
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
            llm_suggested_path: None,
            llm_path_confidence: None,
            llm_path_reason: None,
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
        triage_summary: None,
        disk_layout: None,
    })
}
