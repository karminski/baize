use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use crate::pipeline::RecoveredBlob;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct LlmQualityReview {
    pub is_real_file: bool,
    pub score: u8,
    pub reason: String,
    #[serde(default)]
    pub recommended_action: String,
}

pub fn should_review_with_llm(blob: &RecoveredBlob) -> bool {
    blob.integrity != "carved"
        || blob.quality_score.unwrap_or(100) < 70
        || matches!(blob.source.as_str(), "text_like")
}

pub fn review_blob_quality(client: &LlmClient, blob: &RecoveredBlob) -> Result<LlmQualityReview> {
    let system = "You assess recovered file fragments. Respond with JSON only: {\"is_real_file\":true,\"score\":0,\"reason\":\"...\",\"recommended_action\":\"keep|inspect|discard\"}. Score is 0-100.";
    let user = format!(
        "File type: {}\nExtension: .{}\nIntegrity: {}\nCurrent score: {:?}\nSource: {}\nSample:\n{}",
        blob.file_type,
        blob.extension,
        blob.integrity,
        blob.quality_score,
        blob.source,
        sample(&blob.data)
    );
    let raw = block_on_chat(client, system, &user)?;
    parse_quality_review_json(&raw)
}

fn parse_quality_review_json(raw: &str) -> Result<LlmQualityReview> {
    let trimmed = extract_json_object(raw);
    let mut v: LlmQualityReview =
        serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))?;
    v.score = v.score.min(100);
    Ok(v)
}

fn sample(data: &[u8]) -> String {
    let text = String::from_utf8_lossy(data);
    text.chars().take(2000).collect()
}

fn extract_json_object(raw: &str) -> &str {
    if let Some(start) = raw.find('{') {
        if let Some(end) = raw.rfind('}') {
            return &raw[start..=end];
        }
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reviews_low_score_or_text_like_candidates() {
        let mut blob = RecoveredBlob {
            carve_id: 1,
            path: "\\carved\\a.txt".into(),
            output_path: PathBuf::from("a.txt"),
            extension: "txt".into(),
            file_type: "text".into(),
            data: b"hello".to_vec(),
            integrity: "unknown".into(),
            quality_score: Some(80),
            quality_reason: None,
            source: "text_like".into(),
            corrected_file_type: None,
            corrected_extension: None,
            llm_summary: None,
        };
        assert!(should_review_with_llm(&blob));
        blob.source = "magic".into();
        blob.integrity = "carved".into();
        blob.quality_score = Some(90);
        assert!(!should_review_with_llm(&blob));
    }
}
