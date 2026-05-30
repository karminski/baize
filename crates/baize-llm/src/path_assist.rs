use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct PathAssistInput {
    pub file_name: String,
    pub current_path: String,
    pub path_confidence: String,
    pub flat_reason: Option<String>,
    pub content_sample: String,
    pub neighbor_names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PathAssistOutput {
    pub suggested_path: String,
    pub suggested_file_name: String,
    pub confidence: f32,
    pub reason: String,
}

pub fn suggest_layer2_path(
    client: &LlmClient,
    input: &PathAssistInput,
) -> Result<PathAssistOutput> {
    let system = "You assist forensic file recovery. Respond with JSON only: {\"suggested_path\":\"...\",\"suggested_file_name\":\"...\",\"confidence\":0.0,\"reason\":\"...\"}. Do not invent deeply nested paths unless strongly supported.";
    let user = format!(
        "Current path: {}\nFile name: {}\nPath confidence: {}\nFlat reason: {:?}\nNeighbor names: {}\nContent sample:\n{}",
        input.current_path,
        input.file_name,
        input.path_confidence,
        input.flat_reason,
        input.neighbor_names.join(", "),
        truncate(&input.content_sample, 2000)
    );
    let raw = block_on_chat(client, system, &user)?;
    parse_path_assist_json(&raw).or_else(|_| Ok(fallback(input)))
}

fn parse_path_assist_json(raw: &str) -> Result<PathAssistOutput> {
    let trimmed = extract_json_object(raw);
    let mut out: PathAssistOutput =
        serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))?;
    out.confidence = out.confidence.clamp(0.0, 1.0);
    out.suggested_path = sanitize_path(&out.suggested_path);
    out.suggested_file_name = sanitize_name(&out.suggested_file_name);
    Ok(out)
}

fn fallback(input: &PathAssistInput) -> PathAssistOutput {
    PathAssistOutput {
        suggested_path: input.current_path.clone(),
        suggested_file_name: input.file_name.clone(),
        confidence: 0.0,
        reason: "fallback: could not parse path assist response".into(),
    }
}

fn sanitize_path(path: &str) -> String {
    let mut out = path.replace('/', "\\");
    if !out.starts_with('\\') {
        out.insert(0, '\\');
    }
    out.split('\\')
        .map(sanitize_name)
        .collect::<Vec<_>>()
        .join("\\")
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    cleaned.trim().chars().take(120).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_suggested_path() {
        let parsed = parse_path_assist_json(
            r#"{"suggested_path":"docs/finance/report?.txt","suggested_file_name":"report?.txt","confidence":1.5,"reason":"x"}"#,
        )
        .unwrap();
        assert_eq!(parsed.confidence, 1.0);
        assert_eq!(parsed.suggested_file_name, "report_.txt");
        assert!(parsed.suggested_path.starts_with('\\'));
    }
}
