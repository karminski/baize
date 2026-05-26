use crate::types::{DeletedFileInfo, RecoverResult, RecoveredFile};
use crate::{CoreError, Result};
use baize_ntfs::{CarvedVolume, OutputLayout};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn recover_carved_files(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
    disk_offsets: Option<&[u64]>,
) -> Result<RecoverResult> {
    let image_path = image_path.as_ref();
    if !image_path.exists() {
        return Err(CoreError::ImageNotFound(image_path.display().to_string()));
    }

    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir).map_err(|e| CoreError::Recover(e.to_string()))?;

    let mut volume = CarvedVolume::open_carve(image_path)?;
    let (entries, _stats, mut warnings) = volume.scan_files()?;

    let id_set: Option<HashSet<u64>> = mft_ids.map(|ids| ids.iter().copied().collect());
    let offset_set: Option<HashSet<u64>> = disk_offsets.map(|ids| ids.iter().copied().collect());

    let mut recovered = Vec::new();
    let skipped = Vec::new();
    let mut tree_recovered = 0usize;
    let mut flat_recovered = 0usize;

    for entry in entries {
        let info = DeletedFileInfo {
            mft_index: entry.mft_index,
            disk_offset: Some(entry.disk_offset),
            path: entry.path.clone(),
            file_name: entry.file_name.clone(),
            size: entry.size,
            recoverable: true,
            reason: None,
            modified: entry.modified,
            path_confidence: Some(entry.path_confidence),
            output_layout: Some(entry.output_layout),
            flat_reason: entry.flat_reason.clone(),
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
        };

        if let Some(ref ids) = id_set {
            if !ids.contains(&entry.mft_index) {
                continue;
            }
        }
        if let Some(ref offsets) = offset_set {
            if !offsets.contains(&entry.disk_offset) {
                continue;
            }
        }

        let data = volume
            .read_data_at(entry.disk_offset)
            .map_err(|e| CoreError::Recover(e.to_string()))?;

        let output_path = output_path_for_layer2(
            output_dir,
            &entry.path,
            &entry.file_name,
            entry.mft_index,
            entry.disk_offset,
            entry.output_layout,
        );

        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::Recover(e.to_string()))?;
        }
        fs::write(&output_path, &data).map_err(|e| CoreError::Recover(e.to_string()))?;

        if entry.output_layout == OutputLayout::Flat {
            flat_recovered += 1;
        } else {
            tree_recovered += 1;
        }

        let sha256 = hex::encode(Sha256::digest(&data));

        recovered.push(RecoveredFile {
            mft_index: entry.mft_index,
            disk_offset: Some(entry.disk_offset),
            path: entry.path,
            output_path: output_path.display().to_string(),
            size: data.len() as u64,
            sha256,
            path_confidence: Some(entry.path_confidence),
            output_layout: Some(entry.output_layout),
            file_type: None,
            corrected_file_type: None,
            corrected_extension: None,
            quality_score: None,
            quality_reason: None,
            source: None,
            llm_summary: None,
        });

        let _ = info;
    }

    if flat_recovered > 0 {
        warnings.push(format!(
            "Recovered {flat_recovered} file(s) to flat layout under _flat/ (directory tree reconstruction failed)."
        ));
    }

    Ok(RecoverResult {
        image: image_path.display().to_string(),
        output_dir: output_dir.display().to_string(),
        layer: 2,
        warnings,
        tree_recovered,
        flat_recovered,
        recovered,
        skipped,
        llm_report_path: None,
        llm_renamed: None,
        llm_repaired: None,
    })
}

fn output_path_for_layer2(
    output_dir: &Path,
    logical_path: &str,
    file_name: &str,
    mft_index: u64,
    disk_offset: u64,
    layout: OutputLayout,
) -> PathBuf {
    match layout {
        OutputLayout::Flat => {
            let safe_name = sanitize_filename(file_name);
            output_dir
                .join("_flat")
                .join(format!("{safe_name}_mft{mft_index}_off{disk_offset:x}"))
        }
        OutputLayout::Tree => {
            let trimmed = logical_path.trim_start_matches('\\').replace('\\', "/");
            if trimmed.is_empty() || trimmed.starts_with("?/") {
                output_dir
                    .join("_partial")
                    .join(format!("{file_name}_mft{mft_index}"))
            } else {
                output_dir.join(trimmed)
            }
        }
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect()
}
