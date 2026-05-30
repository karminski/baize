use crate::source::ensure_source_accessible;
use crate::types::{LlmRecoverOptions, RecoverResult, RecoveredFile};
use crate::{CoreError, Result, ScanProgress};
use baize_llm::{content_sample, suggest_layer2_path, LlmClient, LlmConfig, PathAssistInput};
use baize_ntfs::{CarveOptions, CarvedVolume, OutputLayout};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn recover_carved_files(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
    disk_offsets: Option<&[u64]>,
    llm: &LlmRecoverOptions,
) -> Result<RecoverResult> {
    recover_carved_files_with_options(
        image_path,
        output_dir,
        mft_ids,
        disk_offsets,
        llm,
        CarveOptions::default(),
        None,
    )
}

pub fn recover_carved_files_with_options(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
    disk_offsets: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    carve_options: CarveOptions,
    progress: Option<&dyn ScanProgress>,
) -> Result<RecoverResult> {
    let image_path = image_path.as_ref();
    ensure_source_accessible(image_path)?;

    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir).map_err(|e| CoreError::Recover(e.to_string()))?;

    let mut volume = CarvedVolume::open_carve_with_options(image_path, carve_options)?;
    let (entries, _stats, mut warnings) = volume.scan_files()?;

    let id_set: Option<HashSet<u64>> = mft_ids.map(|ids| ids.iter().copied().collect());
    let offset_set: Option<HashSet<u64>> = disk_offsets.map(|ids| ids.iter().copied().collect());

    let mut recovered = Vec::new();
    let skipped = Vec::new();
    let mut tree_recovered = 0usize;
    let mut flat_recovered = 0usize;
    let path_assist_client = if llm.enabled && llm.enable_path_assist {
        let config = LlmConfig::from_env().map_err(|e| CoreError::Recover(e.to_string()))?;
        Some(LlmClient::new(config).map_err(|e| CoreError::Recover(e.to_string()))?)
    } else {
        None
    };
    let neighbor_names: Vec<String> = entries.iter().map(|e| e.file_name.clone()).collect();

    let to_recover: Vec<_> = entries
        .into_iter()
        .filter(|entry| {
            if let Some(ref ids) = id_set {
                if !ids.contains(&entry.mft_index) {
                    return false;
                }
            }
            if let Some(ref offsets) = offset_set {
                if !offsets.contains(&entry.disk_offset) {
                    return false;
                }
            }
            true
        })
        .collect();

    let total_bytes = to_recover.iter().map(|e| e.size.max(1)).sum::<u64>().max(1);
    if let Some(p) = progress {
        p.on_bytes(0, total_bytes);
    }

    let mut bytes_done = 0u64;

    for entry in to_recover {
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

        bytes_done = bytes_done.saturating_add(data.len() as u64);
        if let Some(p) = progress {
            p.on_bytes(bytes_done.min(total_bytes), total_bytes);
        }

        if entry.output_layout == OutputLayout::Flat {
            flat_recovered += 1;
        } else {
            tree_recovered += 1;
        }

        let sha256 = hex::encode(Sha256::digest(&data));

        let mut recovered_file = RecoveredFile {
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
            llm_suggested_path: None,
            llm_path_confidence: None,
            llm_path_reason: None,
            source_layer: Some(2),
            duplicate_of: None,
            selected_as_best: None,
            selection_reason: None,
        };

        if let Some(client) = path_assist_client.as_ref() {
            if should_assist_path(entry.path_confidence, entry.output_layout) {
                let sample = content_sample(&data, "unknown");
                match suggest_layer2_path(
                    client,
                    &PathAssistInput {
                        file_name: entry.file_name.clone(),
                        current_path: recovered_file.path.clone(),
                        path_confidence: format!("{:?}", entry.path_confidence).to_lowercase(),
                        flat_reason: entry.flat_reason.clone(),
                        content_sample: sample,
                        neighbor_names: neighbor_names.clone(),
                    },
                ) {
                    Ok(suggestion) => {
                        recovered_file.llm_suggested_path = Some(suggestion.suggested_path);
                        recovered_file.llm_path_confidence = Some(suggestion.confidence);
                        recovered_file.llm_path_reason = Some(suggestion.reason);
                    }
                    Err(e) => warnings.push(format!("Layer 2 path assist failed: {e}")),
                }
            }
        }

        recovered.push(recovered_file);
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
        dedupe_summary: None,
        triage_summary: None,
    })
}

fn should_assist_path(confidence: baize_ntfs::PathConfidence, layout: OutputLayout) -> bool {
    layout == OutputLayout::Flat || !matches!(confidence, baize_ntfs::PathConfidence::High)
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
