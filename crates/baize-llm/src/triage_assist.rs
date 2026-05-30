use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct TriageAssistOutput {
    pub scenario: String,
    pub recommended_layer: u8,
    #[serde(default)]
    pub reason: String,
}

pub fn assist_triage_scenario(
    client: &LlmClient,
    signals: &TriageSignalsInput,
    deterministic_layer: u8,
) -> Result<TriageAssistOutput> {
    let system = "You triage NTFS recovery scenarios. Respond with JSON only: {\"scenario\":\"accidental_delete|quick_format|total_destruction|unknown\",\"recommended_layer\":1|2|3,\"reason\":\"...\"}. Prefer the deepest layer needed when uncertain.";
    let user = format!(
        "Deterministic recommended layer: {deterministic_layer}\n\
         boot_valid={}\n\
         mft_parse_ratio={:.3}\n\
         mft_sample_count={}\n\
         deleted_count={}\n\
         recoverable_deleted={}\n\
         l1_recoverable_count={}\n\
         l2_recoverable_count={}",
        signals.boot_valid,
        signals.mft_parse_ratio,
        signals.mft_sample_count,
        signals.deleted_count,
        signals.recoverable_deleted,
        signals.l1_recoverable_count,
        signals.l2_recoverable_count
    );
    let raw = block_on_chat(client, system, &user)?;
    parse_triage_assist_json(&raw)
}

#[derive(Debug, Clone)]
pub struct TriageSignalsInput {
    pub boot_valid: bool,
    pub mft_parse_ratio: f64,
    pub mft_sample_count: u32,
    pub deleted_count: usize,
    pub recoverable_deleted: usize,
    pub l1_recoverable_count: usize,
    pub l2_recoverable_count: usize,
}

fn parse_triage_assist_json(raw: &str) -> Result<TriageAssistOutput> {
    let trimmed = extract_json_object(raw);
    let mut v: TriageAssistOutput =
        serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))?;
    v.recommended_layer = v.recommended_layer.clamp(1, 3);
    Ok(v)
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
    fn parses_triage_assist_json() {
        let raw = r#"{"scenario":"quick_format","recommended_layer":2,"reason":"mft intact"}"#;
        let out = parse_triage_assist_json(raw).unwrap();
        assert_eq!(out.recommended_layer, 2);
        assert_eq!(out.scenario, "quick_format");
    }
}
