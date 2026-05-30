use super::types::SearchProfile;
use crate::types::{DeletedFileInfo, ScanResult};

/// Pre-filter deleted files by metadata (extension, path keywords, recoverable).
pub fn metadata_filter<'a>(
    scan: &'a ScanResult,
    profile: &SearchProfile,
    max_candidates: usize,
) -> Vec<&'a DeletedFileInfo> {
    let keywords: Vec<String> = profile
        .doc_kinds
        .iter()
        .chain(profile.should_contain.iter())
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let extensions: Vec<String> = profile
        .extensions
        .iter()
        .map(|e| {
            let e = e.trim_start_matches('.').to_ascii_lowercase();
            e
        })
        .collect();

    let mut out: Vec<&DeletedFileInfo> = scan
        .files
        .iter()
        .filter(|f| f.recoverable)
        .filter(|f| {
            if extensions.is_empty() {
                return true;
            }
            let ext = f
                .path
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let ft = f
                .file_type
                .as_deref()
                .or(f.corrected_file_type.as_deref())
                .unwrap_or("")
                .to_ascii_lowercase();
            extensions.iter().any(|e| ext == *e || ft == *e)
        })
        .filter(|f| {
            if keywords.is_empty() {
                return true;
            }
            let path_l = f.path.to_ascii_lowercase();
            let name_l = f.file_name.to_ascii_lowercase();
            keywords
                .iter()
                .any(|kw| path_l.contains(kw) || name_l.contains(kw))
                || profile.must_contain.is_empty()
        })
        .filter(|f| size_in_range(f.size, profile.size_range))
        .collect();

    if out.is_empty()
        && !scan.files.is_empty()
        && extensions.is_empty()
        && keywords.is_empty()
        && profile.must_contain.is_empty()
    {
        out = scan
            .files
            .iter()
            .filter(|f| f.recoverable)
            .take(max_candidates)
            .collect();
    }

    out.truncate(max_candidates);
    out
}

fn size_in_range(size: u64, range: Option<(u64, u64)>) -> bool {
    match range {
        Some((min, max)) => size >= min && size <= max,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::DeletedFileInfo;

    fn file(path: &str, ext_hint: &str) -> DeletedFileInfo {
        DeletedFileInfo {
            mft_index: 1,
            disk_offset: None,
            path: path.into(),
            file_name: path.rsplit('\\').next().unwrap_or(path).into(),
            size: 1000,
            recoverable: true,
            reason: None,
            modified: None,
            path_confidence: None,
            output_layout: None,
            flat_reason: None,
            integrity: None,
            carve_id: None,
            file_type: Some(ext_hint.into()),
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
    fn filters_by_extension() {
        let scan = ScanResult {
            image: "x.img".into(),
            layer: 1,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: 2,
            recoverable_count: 2,
            files: vec![
                file(r"\docs\contract.pdf", "pdf"),
                file(r"\pics\photo.jpg", "jpg"),
            ],
            triage_summary: None,
            disk_layout: None,
        };
        let profile = SearchProfile {
            extensions: vec!["pdf".into()],
            ..Default::default()
        };
        let hits = metadata_filter(&scan, &profile, 50);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].path.contains("contract"));
    }
}
