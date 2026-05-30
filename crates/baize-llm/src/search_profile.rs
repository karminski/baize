use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::Deserialize;

/// JSON shape returned by LLM and deserialized into baize-core `SearchProfile`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchProfileJson {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub doc_kinds: Vec<String>,
    #[serde(default)]
    pub must_contain: Vec<String>,
    #[serde(default)]
    pub should_contain: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default, alias = "office_probe_limit_bytes")]
    pub file_probe_limit_bytes: Option<usize>,
}

pub fn parse_search_profile(
    client: &LlmClient,
    clues: &str,
    digest_json: Option<&str>,
) -> Result<SearchProfileJson> {
    let system = r#"You extract file recovery search constraints from user clues.
Respond with JSON only:
{"description":"...","doc_kinds":[],"must_contain":[],"should_contain":[],"extensions":[],"file_probe_limit_bytes":null}
Rules: put phone numbers in must_contain; contract-related words in doc_kinds; infer pdf/docx/xlsx extensions for contracts.
If user mentions file size (e.g. 5MB), set file_probe_limit_bytes to size in bytes (5MB = 5242880).
Do not invent file paths or claim you searched disk."#;
    let mut user = format!("User clues:\n{clues}");
    if let Some(digest) = digest_json {
        user.push_str("\n\nScan summary (metadata only, no file bodies):\n");
        user.push_str(digest);
    }
    let raw = block_on_chat(client, system, &user)?;
    parse_profile_json(&raw)
}

fn parse_profile_json(raw: &str) -> Result<SearchProfileJson> {
    let trimmed = extract_json_object(raw);
    serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))
}

fn extract_json_object(raw: &str) -> &str {
    if let Some(start) = raw.find('{') {
        if let Some(end) = raw.rfind('}') {
            return &raw[start..=end];
        }
    }
    raw
}
