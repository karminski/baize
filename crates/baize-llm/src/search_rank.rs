use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct FeatureHitCard {
    pub mft_index: u64,
    pub path: String,
    pub size: u64,
    pub ext: String,
    pub evidence: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeatureRankEntry {
    pub mft_index: u64,
    pub score: f32,
    #[serde(default)]
    pub reason: String,
}

pub fn rank_feature_hits_batch(
    client: &LlmClient,
    cards: &[FeatureHitCard],
    context: &str,
) -> Result<Vec<FeatureRankEntry>> {
    if cards.is_empty() {
        return Ok(Vec::new());
    }
    let system = r#"Rank recovery candidates by relevance to user clues.
Respond with JSON array only: [{"mft_index":1,"score":0.9,"reason":"short"}]
reason max 50 chars. Use only provided evidence; do not invent byte hits."#;
    let payload = serde_json::to_string(cards).map_err(|e| LlmError::Parse(e.to_string()))?;
    let user = format!("Context: {context}\nCandidates:\n{payload}");
    let raw = block_on_chat(client, system, &user)?;
    parse_rank_json(&raw)
}

fn parse_rank_json(raw: &str) -> Result<Vec<FeatureRankEntry>> {
    let trimmed = extract_json_array(raw);
    serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))
}

fn extract_json_array(raw: &str) -> &str {
    if let Some(start) = raw.find('[') {
        if let Some(end) = raw.rfind(']') {
            return &raw[start..=end];
        }
    }
    raw
}
