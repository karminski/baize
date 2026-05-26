use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct FragmentBlock {
    pub id: String,
    pub carve_id: u64,
    pub data: Vec<u8>,
    pub file_type: String,
    pub extension: String,
    pub quality_score: Option<u8>,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct ReassemblyOutput {
    pub output_path: String,
    pub merged_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReassemblyPlan {
    pub order: Vec<String>,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub skip_reason: Option<String>,
    #[serde(default)]
    pub overlaps: Vec<ReassemblyOverlap>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReassemblyOverlap {
    pub a: String,
    pub b: String,
    #[serde(default)]
    pub chars: usize,
}

pub fn reassemble_text_fragments(
    client: &LlmClient,
    output_dir: &Path,
    blocks: &[FragmentBlock],
) -> Result<Option<ReassemblyOutput>> {
    if blocks.len() < 2 {
        return Ok(None);
    }

    let text_blocks: Vec<_> = blocks
        .iter()
        .filter(|b| is_text_like(&b.data) && is_reassemblable_type(b))
        .collect();
    if text_blocks.len() < 2 {
        return Ok(None);
    }

    let clusters = cluster_fragments(&text_blocks);
    if clusters.is_empty() {
        return Ok(None);
    }

    std::fs::create_dir_all(output_dir.join("reassembled"))?;
    let mut total_merged = 0usize;
    let mut output_paths = Vec::new();

    for (cluster_idx, cluster) in clusters.into_iter().enumerate() {
        if cluster.len() < 2 {
            continue;
        }

        let mut prompt = String::from("Order these text fragments for semantic continuity. Reply with JSON only: {\"order\":[\"F0000\",\"F0001\"],\"confidence\":0.0,\"overlaps\":[{\"a\":\"F0000\",\"b\":\"F0001\",\"chars\":0}],\"skip_reason\":null}.\n");
        for b in &cluster {
            let s = String::from_utf8_lossy(&b.data);
            let head: String = s.chars().take(500).collect();
            let tail: String = s
                .chars()
                .rev()
                .take(500)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            prompt.push_str(&format!(
                "\nBlock {} offset=0x{:x} type={} source={} quality={:?}\nHEAD: {}\nTAIL: {}\n",
                b.id, b.carve_id, b.file_type, b.source, b.quality_score, head, tail
            ));
        }

        let system = "You merge related recovered text fragments. Return JSON only. Only include fragments that belong to the same document.";
        let raw = block_on_chat(client, system, &prompt)?;
        let plan = parse_reassembly_plan(&raw, &cluster)?;
        if plan.order.len() < 2 || plan.confidence < 0.35 || plan.skip_reason.is_some() {
            continue;
        }

        let ordered = order_blocks(&plan, &cluster)?;
        let merged = merge_with_overlap(&ordered, &plan);
        let out_path = output_dir
            .join("reassembled")
            .join(format!("reassembled_{cluster_idx:04}.txt"));
        std::fs::write(&out_path, &merged)?;
        total_merged += ordered.len();
        output_paths.push(out_path.display().to_string());
    }

    if total_merged == 0 {
        return Ok(None);
    }

    Ok(Some(ReassemblyOutput {
        output_path: output_paths.join(", "),
        merged_count: total_merged,
    }))
}

pub fn is_text_like(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let printable = data
        .iter()
        .filter(|&&b| b == b'\n' || b == b'\r' || b == b'\t' || (32..=126).contains(&b))
        .count();
    printable * 100 / data.len().max(1) > 80
}

pub fn cluster_fragments<'a>(blocks: &[&'a FragmentBlock]) -> Vec<Vec<&'a FragmentBlock>> {
    let mut groups: BTreeMap<String, Vec<&FragmentBlock>> = BTreeMap::new();
    for block in blocks {
        let fingerprint = keyword_fingerprint(&block.data);
        let key = format!("{}:{}:{fingerprint}", block.file_type, block.source);
        groups.entry(key).or_default().push(*block);
    }
    groups
        .into_values()
        .filter(|group| group.len() >= 2)
        .collect()
}

pub fn merge_with_overlap(blocks: &[&FragmentBlock], plan: &ReassemblyPlan) -> String {
    let mut merged = String::new();
    for (idx, block) in blocks.iter().enumerate() {
        let text = String::from_utf8_lossy(&block.data);
        if idx == 0 {
            merged.push_str(&text);
            continue;
        }
        let prev_id = &blocks[idx - 1].id;
        let overlap = plan
            .overlaps
            .iter()
            .find(|o| &o.a == prev_id && o.b == block.id)
            .map(|o| o.chars)
            .unwrap_or_else(|| detect_overlap_chars(&merged, &text));
        let skip = overlap.min(text.chars().count());
        merged.push_str(&text.chars().skip(skip).collect::<String>());
        if !merged.ends_with('\n') {
            merged.push('\n');
        }
    }
    merged
}

fn parse_reassembly_plan(raw: &str, blocks: &[&FragmentBlock]) -> Result<ReassemblyPlan> {
    let trimmed = extract_json_object(raw);
    let plan: ReassemblyPlan =
        serde_json::from_str(trimmed).map_err(|e| LlmError::Parse(e.to_string()))?;
    if plan.order.is_empty() {
        return Err(LlmError::Parse("empty reassembly order".into()));
    }
    let valid = plan
        .order
        .iter()
        .filter(|id| blocks.iter().any(|b| &b.id == *id))
        .count();
    if valid < 2 {
        return Err(LlmError::Parse("could not parse reassembly order".into()));
    }
    Ok(plan)
}

fn order_blocks<'a>(
    plan: &ReassemblyPlan,
    blocks: &[&'a FragmentBlock],
) -> Result<Vec<&'a FragmentBlock>> {
    let ordered: Vec<&FragmentBlock> = plan
        .order
        .iter()
        .filter_map(|id| blocks.iter().find(|b| &b.id == id).copied())
        .collect();
    if ordered.len() < 2 {
        return Err(LlmError::Parse("could not order fragments".into()));
    }
    Ok(ordered)
}

fn is_reassemblable_type(block: &FragmentBlock) -> bool {
    matches!(
        block.file_type.as_str(),
        "text" | "log" | "csv" | "json" | "rtf"
    ) || block.source == "text_like"
}

fn keyword_fingerprint(data: &[u8]) -> String {
    let text = String::from_utf8_lossy(data).to_ascii_lowercase();
    for key in [
        "report", "invoice", "error", "warn", "info", "csv", "json", "project", "meeting",
    ] {
        if text.contains(key) {
            return key.to_string();
        }
    }
    "generic".into()
}

fn detect_overlap_chars(left: &str, right: &str) -> usize {
    let max = left.chars().count().min(right.chars().count()).min(256);
    for n in (8..=max).rev() {
        let left_tail: String = left
            .chars()
            .rev()
            .take(n)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let right_head: String = right.chars().take(n).collect();
        if left_tail == right_head {
            return n;
        }
    }
    0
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

    fn block(id: &str, text: &str) -> FragmentBlock {
        FragmentBlock {
            id: id.into(),
            carve_id: 0,
            data: text.as_bytes().to_vec(),
            file_type: "text".into(),
            extension: "txt".into(),
            quality_score: Some(90),
            source: "text_like".into(),
        }
    }

    #[test]
    fn overlap_merge_removes_duplicate_boundary() {
        let a = block("F0000", "hello world");
        let b = block("F0001", "world again");
        let plan = ReassemblyPlan {
            order: vec!["F0000".into(), "F0001".into()],
            confidence: 1.0,
            skip_reason: None,
            overlaps: vec![ReassemblyOverlap {
                a: "F0000".into(),
                b: "F0001".into(),
                chars: 5,
            }],
        };
        let merged = merge_with_overlap(&[&a, &b], &plan);
        assert!(merged.starts_with("hello world again"));
    }

    #[test]
    fn clusters_by_type_source_and_keyword() {
        let a = block("F0000", "REPORT alpha");
        let b = block("F0001", "REPORT beta");
        let mut c = block("F0002", "ERROR gamma");
        c.file_type = "log".into();
        let clusters = cluster_fragments(&[&a, &b, &c]);
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].len(), 2);
    }
}
