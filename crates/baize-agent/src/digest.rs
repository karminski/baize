use baize_core::{DeletedFileInfo, ScanResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanDigest {
    pub layer: u8,
    pub image: String,
    pub total_files: usize,
    pub recoverable_count: usize,
    pub top_paths: Vec<String>,
    pub by_extension: HashMap<String, usize>,
    pub sample_files: Vec<SampleFile>,
    pub triage_hint: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleFile {
    pub path: String,
    pub file_name: String,
    pub mft_index: u64,
    pub size: u64,
    pub recoverable: bool,
}

pub fn file_to_sample(f: &DeletedFileInfo) -> SampleFile {
    SampleFile {
        path: f.path.clone(),
        file_name: f.file_name.clone(),
        mft_index: f.mft_index,
        size: f.size,
        recoverable: f.recoverable,
    }
}

pub const DEFAULT_FILE_LIST_LIMIT: usize = 200;
pub const MAX_FILE_SEARCH_LIMIT: usize = 500;

pub const MAX_TOOL_RESULT_JSON_BYTES: usize = 4096;

/// Compact scan summary JSON for LLM profile parsing (no full file list).
pub fn scan_digest_json(result: &ScanResult) -> Option<String> {
    let digest = build_scan_digest(result);
    let json = serde_json::to_string(&digest).ok()?;
    Some(truncate_json_for_tool(json))
}

/// Cap tool-result JSON passed back to the LLM (full scan lists can be huge).
pub fn truncate_json_for_tool(mut json: String) -> String {
    if json.len() > MAX_TOOL_RESULT_JSON_BYTES {
        json.truncate(MAX_TOOL_RESULT_JSON_BYTES);
        json.push_str("…(truncated)");
    }
    json
}

pub fn build_scan_digest(result: &ScanResult) -> ScanDigest {
    let mut by_extension: HashMap<String, usize> = HashMap::new();
    for f in &result.files {
        let ext = f
            .path
            .rsplit('.')
            .next()
            .filter(|e| !e.is_empty() && !e.contains('\\'))
            .unwrap_or("(no ext)")
            .to_ascii_lowercase();
        *by_extension.entry(ext).or_default() += 1;
    }

    let mut paths: Vec<_> = result.files.iter().map(|f| f.path.clone()).collect();
    paths.sort();
    paths.truncate(10);

    let sample_files: Vec<SampleFile> = result
        .files
        .iter()
        .take(5)
        .map(file_to_sample)
        .collect();

    let triage_hint = result.triage_summary.as_ref().map(|t| {
        format!(
            "scenario={:?} recommended_layer={}",
            t.scenario, t.recommended_layer
        )
    });

    ScanDigest {
        layer: result.layer,
        image: result.image.clone(),
        total_files: result.deleted_count,
        recoverable_count: result.recoverable_count,
        top_paths: paths,
        by_extension,
        sample_files,
        triage_hint,
        warnings: result.warnings.clone(),
    }
}

pub fn filter_candidates(result: &ScanResult, pattern: &str) -> Vec<SampleFile> {
    filter_candidates_with_limit(result, pattern, DEFAULT_FILE_LIST_LIMIT)
}

pub fn filter_candidates_with_limit(
    result: &ScanResult,
    pattern: &str,
    limit: usize,
) -> Vec<SampleFile> {
    let limit = limit.clamp(1, MAX_FILE_SEARCH_LIMIT);
    let pat = pattern.trim().to_ascii_lowercase();

    let mut files: Vec<&DeletedFileInfo> = if pat.is_empty() {
        result.files.iter().collect()
    } else {
        result
            .files
            .iter()
            .filter(|f| file_matches_pattern(f, &pat))
            .collect()
    };

    if pat.is_empty() {
        files.sort_by(|a, b| a.path.cmp(&b.path));
    } else {
        files.sort_by(|a, b| {
            file_match_rank(a, &pat)
                .cmp(&file_match_rank(b, &pat))
                .then_with(|| a.path.cmp(&b.path))
        });
    }

    files.into_iter().take(limit).map(file_to_sample).collect()
}

fn file_matches_pattern(f: &DeletedFileInfo, pat: &str) -> bool {
    let path = f.path.to_ascii_lowercase();
    let name = f.file_name.to_ascii_lowercase();
    name.starts_with(pat)
        || path.contains(pat)
        || path
            .split(['\\', '/'])
            .any(|seg| seg.starts_with(pat) || seg.contains(pat))
}

/// Lower rank = better match (prefix on file name best).
fn file_match_rank(f: &DeletedFileInfo, pat: &str) -> u8 {
    let name = f.file_name.to_ascii_lowercase();
    if name.starts_with(pat) {
        return 0;
    }
    if name.contains(pat) {
        return 1;
    }
    let path = f.path.to_ascii_lowercase();
    if path
        .split(['\\', '/'])
        .any(|seg| seg.starts_with(pat))
    {
        return 2;
    }
    if path.contains(pat) {
        return 3;
    }
    4
}

#[cfg(test)]
mod tests {
    use super::*;
    use baize_core::ScanResult;

    fn scan_with_files(files: Vec<DeletedFileInfo>) -> ScanResult {
        ScanResult {
            image: "x.img".into(),
            layer: 2,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: files.len(),
            recoverable_count: files.len(),
            files,
            triage_summary: None,
            disk_layout: None,
        }
    }

    fn file(name: &str, path: &str, mft: u64) -> DeletedFileInfo {
        DeletedFileInfo {
            mft_index: mft,
            disk_offset: None,
            path: path.into(),
            file_name: name.into(),
            size: 1024,
            recoverable: true,
            reason: None,
            modified: None,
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
        }
    }

    #[test]
    fn prefix_match_ranks_file_name_first() {
        let scan = scan_with_files(vec![
            file("photo_backup.jpg", r"\pics\photo_backup.jpg", 1),
            file("a.png", r"\photos\a.png", 2),
        ]);
        let hits = filter_candidates_with_limit(&scan, "a", 10);
        assert_eq!(hits[0].file_name, "a.png");
    }

    #[test]
    fn empty_pattern_returns_sorted_list() {
        let scan = scan_with_files(vec![
            file("b.txt", r"\b.txt", 1),
            file("a.txt", r"\a.txt", 2),
        ]);
        let hits = filter_candidates(&scan, "");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].file_name, "a.txt");
    }
}
