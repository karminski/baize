use baize_ntfs::{OutputLayout, PathConfidence, TreeStats};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecoveryLayer {
    Layer1 = 1,
    Layer2 = 2,
    Layer3 = 3,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CarveStats {
    pub by_type: HashMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletedFileInfo {
    pub mft_index: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_offset: Option<u64>,
    pub path: String,
    pub file_name: String,
    pub size: u64,
    pub recoverable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_confidence: Option<PathConfidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_layout: Option<OutputLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carve_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrected_file_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrected_extension: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_score: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_renamed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub image: String,
    pub layer: u8,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_stats: Option<TreeStats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carve_stats: Option<CarveStats>,
    pub deleted_count: usize,
    pub recoverable_count: usize,
    pub files: Vec<DeletedFileInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveredFile {
    pub mft_index: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_offset: Option<u64>,
    pub path: String,
    pub output_path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_confidence: Option<PathConfidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_layout: Option<OutputLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrected_file_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrected_extension: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_score: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverResult {
    pub image: String,
    pub output_dir: String,
    pub layer: u8,
    pub warnings: Vec<String>,
    pub tree_recovered: usize,
    pub flat_recovered: usize,
    pub recovered: Vec<RecoveredFile>,
    pub skipped: Vec<DeletedFileInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_report_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_renamed: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_repaired: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct LlmRecoverOptions {
    pub enabled: bool,
    pub enable_naming: bool,
    pub enable_repair: bool,
    pub enable_reassembly: bool,
    pub enable_extraction: bool,
    pub enable_quality_review: bool,
    pub enable_type_correction: bool,
}

pub(crate) fn is_recoverable_layer1(r: baize_ntfs::Recoverability) -> bool {
    matches!(r, baize_ntfs::Recoverability::Recoverable)
}

pub(crate) fn recoverability_reason_layer1(r: baize_ntfs::Recoverability) -> Option<String> {
    match r {
        baize_ntfs::Recoverability::Recoverable => None,
        baize_ntfs::Recoverability::ClusterReallocated => Some("cluster_reallocated".into()),
        baize_ntfs::Recoverability::NoData => Some("no_data".into()),
    }
}

impl ScanResult {
    pub fn layer1_empty(image: String) -> Self {
        Self {
            image,
            layer: 1,
            warnings: Vec::new(),
            tree_stats: None,
            carve_stats: None,
            deleted_count: 0,
            recoverable_count: 0,
            files: Vec::new(),
        }
    }
}
