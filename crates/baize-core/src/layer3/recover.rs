use crate::types::{LlmRecoverOptions, RecoverResult, RecoveredFile};
use crate::{CoreError, Result};
use baize_carve::CarveVolume;
use baize_llm::{LlmClient, LlmConfig, LlmPipeline, PipelineOptions, RecoveredBlob};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub fn recover_carved_blobs(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    carve_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
) -> Result<RecoverResult> {
    let image_path = image_path.as_ref();
    if !image_path.exists() {
        return Err(CoreError::ImageNotFound(image_path.display().to_string()));
    }

    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir.join("carved")).map_err(|e| CoreError::Recover(e.to_string()))?;

    let mut volume =
        CarveVolume::open(image_path).map_err(|e| CoreError::Recover(e.to_string()))?;
    let blobs = volume
        .scan()
        .map_err(|e| CoreError::Recover(e.to_string()))?;

    let id_set: Option<HashSet<u64>> = carve_ids.map(|ids| ids.iter().copied().collect());

    let mut recovered_blobs = Vec::new();
    let mut recovered = Vec::new();
    let mut seq = 0usize;

    for blob in blobs {
        if let Some(ref ids) = id_set {
            if !ids.contains(&blob.disk_offset) {
                continue;
            }
        }

        let data = volume
            .read_blob(blob.disk_offset, blob.size)
            .map_err(|e| CoreError::Recover(e.to_string()))?;

        let name = format!("Recovered_{seq:04}.{}", blob.extension);
        let out_path = output_dir.join("carved").join(&name);
        fs::write(&out_path, &data).map_err(|e| CoreError::Recover(e.to_string()))?;

        let sha256 = hex::encode(Sha256::digest(&data));
        let path = format!("\\carved\\{name}");

        recovered.push(RecoveredFile {
            mft_index: blob.disk_offset,
            disk_offset: Some(blob.disk_offset),
            path: path.clone(),
            output_path: out_path.display().to_string(),
            size: data.len() as u64,
            sha256,
            path_confidence: None,
            output_layout: None,
            file_type: Some(blob.file_type.clone()),
            corrected_file_type: None,
            corrected_extension: None,
            quality_score: blob.quality_score,
            quality_reason: blob.quality_reason.clone(),
            source: Some(blob.source.clone()),
            llm_summary: None,
        });

        recovered_blobs.push(RecoveredBlob {
            carve_id: blob.disk_offset,
            path,
            output_path: out_path,
            extension: blob.extension.clone(),
            file_type: blob.file_type.clone(),
            data,
            integrity: blob.integrity.clone(),
            quality_score: blob.quality_score,
            quality_reason: blob.quality_reason.clone(),
            source: blob.source.clone(),
            corrected_file_type: None,
            corrected_extension: None,
            llm_summary: None,
        });

        seq += 1;
    }

    let mut warnings = vec![
        "Layer 3: magic-number carve mode — no original filenames.".into(),
        "Layer 3: text-like candidates are heuristic and may include false positives.".into(),
    ];
    let mut llm_report_path = None;
    let mut llm_renamed = None;
    let mut llm_repaired = None;

    if llm.enabled {
        let config = LlmConfig::from_env().map_err(|e| CoreError::Recover(e.to_string()))?;
        let client = LlmClient::new(config).map_err(|e| CoreError::Recover(e.to_string()))?;
        let pipeline = LlmPipeline::new(client);
        let opts = PipelineOptions {
            enable_naming: llm.enable_naming,
            enable_repair: llm.enable_repair,
            enable_reassembly: llm.enable_reassembly,
            enable_extraction: llm.enable_extraction,
            enable_quality_review: llm.enable_quality_review,
            enable_type_correction: llm.enable_type_correction,
        };
        let pr = pipeline
            .run(output_dir, recovered_blobs, &opts)
            .map_err(|e| CoreError::Recover(e.to_string()))?;

        warnings.extend(pr.warnings);
        llm_report_path = pr.llm_report_path;
        if pr.renamed_count > 0 {
            llm_renamed = Some(pr.renamed_count);
            warnings.push(format!("LLM renamed {} file(s).", pr.renamed_count));
        }
        if pr.type_corrected_count > 0 {
            warnings.push(format!(
                "LLM corrected type for {} file(s).",
                pr.type_corrected_count
            ));
        }
        if pr.quality_reviewed_count > 0 {
            warnings.push(format!(
                "LLM reviewed quality for {} file(s).",
                pr.quality_reviewed_count
            ));
        }
        if pr.repaired_count > 0 {
            llm_repaired = Some(pr.repaired_count);
            warnings.push(format!("LLM repaired {} file(s).", pr.repaired_count));
        }
        if pr.reassembled_count > 0 {
            warnings.push(format!(
                "LLM reassembled {} fragment(s).",
                pr.reassembled_count
            ));
        }

        // Update recovered paths from pipeline blobs
        for (i, blob) in pr.blobs.iter().enumerate() {
            if i < recovered.len() {
                recovered[i].output_path = blob.output_path.display().to_string();
                recovered[i].file_type = Some(blob.file_type.clone());
                recovered[i].corrected_file_type = blob.corrected_file_type.clone();
                recovered[i].corrected_extension = blob.corrected_extension.clone();
                recovered[i].quality_score = blob.quality_score;
                recovered[i].quality_reason = blob.quality_reason.clone();
                recovered[i].source = Some(blob.source.clone());
                recovered[i].llm_summary = blob.llm_summary.clone();
            }
        }
    }

    Ok(RecoverResult {
        image: image_path.display().to_string(),
        output_dir: output_dir.display().to_string(),
        layer: 3,
        warnings,
        tree_recovered: recovered.len(),
        flat_recovered: 0,
        recovered,
        skipped: Vec::new(),
        llm_report_path,
        llm_renamed,
        llm_repaired,
    })
}
