use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct NamingInput {
    pub carve_id: u64,
    pub extension: String,
    pub sample: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NamingOutput {
    pub filename: String,
    pub summary: String,
}

pub fn suggest_name(client: &LlmClient, input: &NamingInput) -> Result<NamingOutput> {
    let system = "You are a file recovery assistant. Respond with JSON only: {\"filename\":\"...\",\"summary\":\"...\"}. Filename max 15 chars, no path separators. Summary max 50 chars.";
    let user = format!(
        "Extension: .{}\nContent sample:\n{}",
        input.extension,
        truncate(&input.sample, 2000)
    );
    let raw = block_on_chat(client, system, &user)?;
    parse_naming_json(&raw).or_else(|_| Ok(fallback_naming(input)))
}

fn parse_naming_json(raw: &str) -> Result<NamingOutput> {
    let trimmed = extract_json_object(raw);
    let v: NamingOutput =
        serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))?;
    Ok(v)
}

fn fallback_naming(input: &NamingInput) -> NamingOutput {
    NamingOutput {
        filename: format!("recovered_{:x}", input.carve_id),
        summary: format!("Recovered .{} blob", input.extension),
    }
}

pub fn content_sample(data: &[u8], file_type: &str) -> String {
    let text = String::from_utf8_lossy(data);
    let sample = truncate(&text, 2000);
    if sample
        .chars()
        .filter(|c| c.is_ascii_graphic() || c.is_whitespace())
        .count()
        > 32
    {
        return sample;
    }
    if file_type == "pdf" {
        return truncate(&text, 2000);
    }
    format!("[binary {} bytes]", data.len())
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn extract_json_object(raw: &str) -> &str {
    if let Some(start) = raw.find('{') {
        if let Some(end) = raw.rfind('}') {
            return &raw[start..=end];
        }
    }
    raw
}
