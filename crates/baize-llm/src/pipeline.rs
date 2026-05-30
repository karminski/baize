use crate::client::LlmClient;
use crate::error::Result;
use crate::extraction::{write_extraction_report, DebrisSample};
use crate::naming::{content_sample, suggest_name, NamingInput};
use crate::reassembly::{reassemble_text_fragments, FragmentBlock};
use crate::repair::{repair_file, RepairInput};
use crate::scoring::{review_blob_quality, should_review_with_llm};
use crate::triage_policy::{
    should_extract_with_llm, should_name_with_llm, should_repair_with_llm,
    should_type_correct_with_llm, TriageLlmPolicy,
};
use crate::type_correction::{
    correct_file_type, deterministic_type_correction, strip_duplicate_extension,
    TypeCorrectionInput,
};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct PipelineOptions {
    pub enable_naming: bool,
    pub enable_repair: bool,
    pub enable_reassembly: bool,
    pub enable_extraction: bool,
    pub enable_quality_review: bool,
    pub enable_type_correction: bool,
    pub triage_policy: Option<TriageLlmPolicy>,
}

#[derive(Debug, Clone)]
pub struct RecoveredBlob {
    pub carve_id: u64,
    pub path: String,
    pub output_path: PathBuf,
    pub extension: String,
    pub file_type: String,
    pub data: Vec<u8>,
    pub integrity: String,
    pub quality_score: Option<u8>,
    pub quality_reason: Option<String>,
    pub source: String,
    pub corrected_file_type: Option<String>,
    pub corrected_extension: Option<String>,
    pub llm_summary: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PipelineResult {
    pub renamed_count: usize,
    pub repaired_count: usize,
    pub reassembled_count: usize,
    pub quality_reviewed_count: usize,
    pub type_corrected_count: usize,
    pub llm_report_path: Option<String>,
    pub warnings: Vec<String>,
    pub blobs: Vec<RecoveredBlob>,
}

pub struct LlmPipeline {
    client: LlmClient,
}

impl LlmPipeline {
    pub fn new(client: LlmClient) -> Self {
        Self { client }
    }

    pub fn run(
        &self,
        output_dir: &Path,
        blobs: Vec<RecoveredBlob>,
        opts: &PipelineOptions,
    ) -> Result<PipelineResult> {
        let mut result = PipelineResult {
            blobs,
            ..Default::default()
        };

        if opts.enable_type_correction {
            for blob in &mut result.blobs {
                let input = TypeCorrectionInput {
                    extension: blob.extension.clone(),
                    file_type: blob.file_type.clone(),
                    data: blob.data.clone(),
                };
                if let Some(policy) = &opts.triage_policy {
                    if policy.enabled {
                        if let Some(c) = deterministic_type_correction(&input) {
                            if apply_type_correction(blob, &c) {
                                result.type_corrected_count += 1;
                            }
                            continue;
                        }
                        if !should_type_correct_with_llm(blob, policy) {
                            continue;
                        }
                    }
                }
                match correct_file_type(&self.client, &input) {
                    Ok(c) => {
                        if apply_type_correction(blob, &c) {
                            result.type_corrected_count += 1;
                        }
                    }
                    Err(e) => result.warnings.push(format!("type correction failed: {e}")),
                }
            }
        }

        if opts.enable_quality_review {
            for blob in &mut result.blobs {
                if !should_review_with_llm(blob) {
                    continue;
                }
                match review_blob_quality(&self.client, blob) {
                    Ok(review) => {
                        blob.quality_score = Some(review.score);
                        blob.quality_reason = Some(merge_reason(
                            blob.quality_reason.as_deref(),
                            &format!(
                                "llm quality: real={} action={} reason={}",
                                review.is_real_file, review.recommended_action, review.reason
                            ),
                        ));
                        result.quality_reviewed_count += 1;
                    }
                    Err(e) => result.warnings.push(format!("quality review failed: {e}")),
                }
            }
        }

        if opts.enable_naming {
            for blob in &mut result.blobs {
                if let Some(policy) = &opts.triage_policy {
                    if policy.enabled && !should_name_with_llm(blob, policy) {
                        continue;
                    }
                }
                let sample = content_sample(&blob.data, &blob.file_type);
                match suggest_name(
                    &self.client,
                    &NamingInput {
                        carve_id: blob.carve_id,
                        extension: blob.extension.clone(),
                        sample,
                    },
                ) {
                    Ok(n) => {
                        blob.llm_summary = Some(n.summary);
                        let base = strip_duplicate_extension(&n.filename, &blob.extension);
                        let safe = sanitize_filename(&base);
                        let new_path = output_dir
                            .join("carved")
                            .join(format!("{safe}.{}", blob.extension));
                        if let Some(parent) = new_path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if std::fs::write(&new_path, &blob.data).is_ok() {
                            blob.output_path = new_path;
                            result.renamed_count += 1;
                        }
                    }
                    Err(e) => result.warnings.push(format!("naming failed: {e}")),
                }
            }
        }

        if opts.enable_repair {
            for blob in result.blobs.clone() {
                if let Some(policy) = &opts.triage_policy {
                    if policy.enabled && !should_repair_with_llm(&blob, policy) {
                        continue;
                    }
                }
                match repair_file(
                    &self.client,
                    output_dir,
                    &RepairInput {
                        path: blob.path.clone(),
                        data: blob.data.clone(),
                        extension: blob.extension.clone(),
                    },
                ) {
                    Ok(r) if r.repaired => result.repaired_count += 1,
                    Ok(_) => {}
                    Err(e) => result.warnings.push(format!("repair failed: {e}")),
                }
            }
        }

        if opts.enable_reassembly {
            let fragments: Vec<FragmentBlock> = result
                .blobs
                .iter()
                .enumerate()
                .filter(|(_, b)| should_reassemble_blob(b))
                .map(|(i, b)| FragmentBlock {
                    id: format!("F{i:04}"),
                    carve_id: b.carve_id,
                    data: b.data.clone(),
                    file_type: b.file_type.clone(),
                    extension: b.extension.clone(),
                    quality_score: b.quality_score,
                    source: b.source.clone(),
                })
                .collect();
            if let Ok(Some(r)) = reassemble_text_fragments(&self.client, output_dir, &fragments) {
                result.reassembled_count = r.merged_count;
                result
                    .warnings
                    .push(format!("Reassembled to {}", r.output_path));
            }
        }

        if opts.enable_extraction {
            let debris: Vec<DebrisSample> = result
                .blobs
                .iter()
                .filter(|b| b.integrity == "truncated")
                .filter(|b| {
                    opts.triage_policy
                        .as_ref()
                        .map(|policy| should_extract_with_llm(b, policy))
                        .unwrap_or(true)
                })
                .map(|b| DebrisSample {
                    carve_id: b.carve_id,
                    sample: content_sample(&b.data, &b.file_type),
                })
                .collect();
            if !debris.is_empty() {
                match write_extraction_report(&self.client, output_dir, &debris) {
                    Ok(p) => result.llm_report_path = Some(p),
                    Err(e) => result.warnings.push(format!("extraction failed: {e}")),
                }
            }
        }

        Ok(result)
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect()
}

fn should_reassemble_blob(blob: &RecoveredBlob) -> bool {
    blob.data.len() < 1024 * 1024
        && (blob.source == "text_like"
            || matches!(
                blob.file_type.as_str(),
                "text" | "log" | "csv" | "json" | "rtf"
            ))
}

fn merge_reason(existing: Option<&str>, new_reason: &str) -> String {
    match existing {
        Some(existing) if !existing.is_empty() => format!("{existing}; {new_reason}"),
        _ => new_reason.to_string(),
    }
}

fn apply_type_correction(
    blob: &mut RecoveredBlob,
    c: &crate::type_correction::TypeCorrectionOutput,
) -> bool {
    let changed =
        c.corrected_extension != blob.extension || c.corrected_file_type != blob.file_type;
    blob.corrected_file_type = Some(c.corrected_file_type.clone());
    blob.corrected_extension = Some(c.corrected_extension.clone());
    blob.file_type = c.corrected_file_type.clone();
    blob.extension = c.corrected_extension.clone();
    if !c.reason.is_empty() {
        blob.quality_reason = Some(merge_reason(
            blob.quality_reason.as_deref(),
            &format!("type correction: {}", c.reason),
        ));
    }
    changed
}
