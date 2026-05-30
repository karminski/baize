use super::office_ooxml::is_ooxml_candidate;
use super::pdf_probe::is_pdf_candidate;
use super::types::{FeatureSearchOptions, SearchProfile};

/// Whether this file should use the larger structured-document read cap (docx/xlsx/pdf).
pub fn is_file_probe_candidate(path: &str, file_type: Option<&str>) -> bool {
    is_ooxml_candidate(path, file_type) || is_pdf_candidate(path, file_type)
}

pub fn file_probe_read_limit(
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    file_size: u64,
) -> usize {
    let cap = profile
        .file_probe_limit
        .unwrap_or(opts.max_bytes_per_probe_file);
    cap.min(file_size.max(1) as usize)
}
