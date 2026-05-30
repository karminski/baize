use crate::source::ensure_source_accessible;
use crate::types::{CarveStats, DeletedFileInfo, ScanResult};
use crate::{CoreError, Result, ScanProgress};
use baize_carve::CarveVolume;
use std::collections::HashMap;
use std::path::Path;

pub fn scan_carved_blobs(image_path: impl AsRef<Path>) -> Result<ScanResult> {
    scan_carved_blobs_with_progress(image_path, None)
}

pub fn scan_carved_blobs_with_progress(
    image_path: impl AsRef<Path>,
    progress: Option<&dyn ScanProgress>,
) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    ensure_source_accessible(image_path)?;

    let volume = open_carve_volume(image_path, progress)?;
    let blobs = volume.scan().map_err(|e| CoreError::Scan(e.to_string()))?;

    let mut by_type: HashMap<String, usize> = HashMap::new();
    let mut files = Vec::new();

    for (seq, blob) in blobs.iter().enumerate() {
        *by_type.entry(blob.file_type.clone()).or_default() += 1;
        let name = format!("Recovered_{seq:04}.{}", blob.extension);
        files.push(DeletedFileInfo {
            mft_index: blob.disk_offset,
            disk_offset: Some(blob.disk_offset),
            carve_id: Some(blob.disk_offset),
            path: format!("\\carved\\{name}"),
            file_name: name,
            size: blob.size,
            recoverable: true,
            reason: None,
            modified: None,
            path_confidence: None,
            output_layout: None,
            flat_reason: None,
            integrity: Some(blob.integrity.clone()),
            file_type: Some(blob.file_type.clone()),
            corrected_file_type: None,
            corrected_extension: None,
            quality_score: blob.quality_score,
            quality_reason: blob.quality_reason.clone(),
            source: Some(blob.source.clone()),
            llm_summary: None,
            llm_renamed: None,
            llm_suggested_path: None,
            llm_path_confidence: None,
            llm_path_reason: None,
        });
    }

    let warnings = vec![
        "Layer 3: magic-number carve mode — no original filenames.".into(),
        "Layer 3: text-like candidates are heuristic and may include false positives.".into(),
    ];

    Ok(ScanResult {
        image: image_path.display().to_string(),
        layer: 3,
        warnings,
        tree_stats: None,
        carve_stats: Some(CarveStats { by_type }),
        deleted_count: files.len(),
        recoverable_count: files.len(),
        files,
        triage_summary: None,
        disk_layout: None,
    })
}

pub fn open_carve_volume(
    image_path: &Path,
    progress: Option<&dyn ScanProgress>,
) -> Result<CarveVolume<baize_io::ReadOnlyDevice>> {
    if let Some(prog) = progress {
        CarveVolume::open_with_progress(image_path, Some(prog))
    } else {
        CarveVolume::open(image_path)
    }
    .map_err(|e| CoreError::Scan(e.to_string()))
}
