use super::office_ooxml::{
    extract_ooxml_preview_text, is_ooxml_candidate, is_ooxml_zip, probe_ooxml_bytes,
};
use super::pdf_probe::{
    extract_pdf_preview_text, is_pdf_candidate, is_pdf_header, probe_pdf_bytes,
};
use super::types::SearchProfile;

/// Build a human-readable preview for a recovered candidate file.
pub fn format_file_preview(
    data: &[u8],
    path: &str,
    file_type: Option<&str>,
    profile: Option<&SearchProfile>,
    max_output_chars: usize,
) -> String {
    let max_output_chars = max_output_chars.max(256);

    if is_ooxml_candidate(path, file_type) {
        if let Some(profile) = profile.filter(|_| is_ooxml_zip(data)) {
            let probed = probe_ooxml_bytes(data, path, profile, max_output_chars);
            if let Some(snippet) = probed.snippet.filter(|s| readable_len(s) > 8) {
                return format!(
                    "[Office document — extracted text around search match]\n{snippet}"
                );
            }
        }
        if let Some(text) = extract_ooxml_preview_text(data, path, max_output_chars) {
            return format!("[Office document — extracted text]\n{text}");
        }
    }

    if is_pdf_candidate(path, file_type) {
        if let Some(profile) = profile.filter(|_| is_pdf_header(data)) {
            let probed = probe_pdf_bytes(data, path, profile, max_output_chars);
            if probed.encrypted {
                return "[PDF preview] File is encrypted; recover locally to open.".into();
            }
            if let Some(snippet) = probed.snippet.filter(|s| readable_len(s) > 8) {
                return format!("[PDF — extracted text around search match]\n{snippet}");
            }
        }
        if let Some(text) = extract_pdf_preview_text(data, max_output_chars) {
            return format!("[PDF — extracted text]\n{text}");
        }
    }

    plain_text_preview(data, max_output_chars)
}

fn plain_text_preview(data: &[u8], max_chars: usize) -> String {
    let text = String::from_utf8_lossy(data);
    if readable_len(&text) > 32 {
        return text.chars().take(max_chars).collect();
    }
    format!(
        "[Binary payload, {} bytes — no readable text extracted; use recover to save the file]",
        data.len()
    )
}

fn readable_len(s: &str) -> usize {
    s.chars()
        .filter(|c| c.is_ascii_graphic() || c.is_whitespace() || !c.is_ascii())
        .filter(|c| !c.is_whitespace())
        .count()
}
