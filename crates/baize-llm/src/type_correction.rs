use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct TypeCorrectionInput {
    pub extension: String,
    pub file_type: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TypeCorrectionOutput {
    pub corrected_file_type: String,
    pub corrected_extension: String,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub reason: String,
}

pub fn correct_file_type(
    client: &LlmClient,
    input: &TypeCorrectionInput,
) -> Result<TypeCorrectionOutput> {
    if let Some(out) = deterministic_type_correction(input) {
        return Ok(out);
    }

    if !should_ask_llm(input) {
        return Ok(no_change(input, "deterministic no-op"));
    }

    let system = "You classify recovered file fragments. Respond with JSON only: {\"corrected_file_type\":\"...\",\"corrected_extension\":\"...\",\"confidence\":0.0,\"reason\":\"...\"}. Do not invent unsupported extensions.";
    let user = format!(
        "Magic file_type: {}\nMagic extension: .{}\nContent sample:\n{}",
        input.file_type,
        input.extension,
        sample(&input.data)
    );
    let raw = block_on_chat(client, system, &user)?;
    parse_type_correction_json(&raw).or_else(|_| Ok(no_change(input, "LLM parse fallback")))
}

pub fn deterministic_type_correction(input: &TypeCorrectionInput) -> Option<TypeCorrectionOutput> {
    if input.file_type == "zip" || input.extension == "zip" {
        let text = String::from_utf8_lossy(&input.data);
        if text.contains("word/document.xml") || text.contains("word/") {
            return Some(TypeCorrectionOutput {
                corrected_file_type: "docx".into(),
                corrected_extension: "docx".into(),
                confidence: 0.95,
                reason: "ZIP contains WordprocessingML paths".into(),
            });
        }
        if text.contains("xl/workbook.xml") || text.contains("xl/") {
            return Some(TypeCorrectionOutput {
                corrected_file_type: "xlsx".into(),
                corrected_extension: "xlsx".into(),
                confidence: 0.95,
                reason: "ZIP contains SpreadsheetML paths".into(),
            });
        }
        if text.contains("ppt/presentation.xml") || text.contains("ppt/") {
            return Some(TypeCorrectionOutput {
                corrected_file_type: "pptx".into(),
                corrected_extension: "pptx".into(),
                confidence: 0.95,
                reason: "ZIP contains PresentationML paths".into(),
            });
        }
    }

    if input.file_type == "gif87" || input.file_type == "gif89" {
        return Some(TypeCorrectionOutput {
            corrected_file_type: "gif".into(),
            corrected_extension: "gif".into(),
            confidence: 1.0,
            reason: "GIF version normalized".into(),
        });
    }

    None
}

pub fn strip_duplicate_extension(filename: &str, extension: &str) -> String {
    let ext = extension.trim_start_matches('.').to_ascii_lowercase();
    let suffix = format!(".{ext}");
    if filename.to_ascii_lowercase().ends_with(&suffix) {
        filename[..filename.len().saturating_sub(suffix.len())].to_string()
    } else {
        filename.to_string()
    }
}

fn should_ask_llm(input: &TypeCorrectionInput) -> bool {
    matches!(
        input.file_type.as_str(),
        "zip" | "text" | "log" | "csv" | "json"
    )
}

fn no_change(input: &TypeCorrectionInput, reason: impl Into<String>) -> TypeCorrectionOutput {
    TypeCorrectionOutput {
        corrected_file_type: input.file_type.clone(),
        corrected_extension: input.extension.clone(),
        confidence: 1.0,
        reason: reason.into(),
    }
}

fn parse_type_correction_json(raw: &str) -> Result<TypeCorrectionOutput> {
    let trimmed = extract_json_object(raw);
    let mut v: TypeCorrectionOutput =
        serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))?;
    v.corrected_extension = v
        .corrected_extension
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if v.corrected_file_type.trim().is_empty() {
        v.corrected_file_type = v.corrected_extension.clone();
    }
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

    #[test]
    fn detects_docx_payload_inside_zip() {
        let input = TypeCorrectionInput {
            extension: "zip".into(),
            file_type: "zip".into(),
            data: b"PK\x03\x04word/document.xml".to_vec(),
        };
        let out = deterministic_type_correction(&input).unwrap();
        assert_eq!(out.corrected_extension, "docx");
    }

    #[test]
    fn strips_duplicate_extension_case_insensitively() {
        assert_eq!(strip_duplicate_extension("Report.PDF", "pdf"), "Report");
        assert_eq!(strip_duplicate_extension("Report", "pdf"), "Report");
    }
}
