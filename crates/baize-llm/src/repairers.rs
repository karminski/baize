use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use std::io::{Cursor, Write};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct RepairArtifact {
    pub data: Vec<u8>,
    pub extension: String,
    pub repair_kind: String,
    pub confidence: f32,
    pub validation_note: String,
}

pub fn repair_markup_fragment(
    client: &LlmClient,
    data: &[u8],
    extension: &str,
) -> Result<Option<RepairArtifact>> {
    let text = String::from_utf8_lossy(data);
    if !(text.contains('<') && text.contains('>')) {
        return Ok(None);
    }

    let fixed = if tags_look_balanced(&text) {
        text.to_string()
    } else {
        let system =
            "You repair truncated markup. Return ONLY balanced XML/HTML text, no markdown.";
        let user = format!("Repair this truncated markup:\n{}", truncate(&text, 8000));
        block_on_chat(client, system, &user)?
    };

    Ok(Some(RepairArtifact {
        data: fixed.trim().as_bytes().to_vec(),
        extension: extension.to_string(),
        repair_kind: "markup_balance".into(),
        confidence: if tags_look_balanced(&fixed) {
            0.75
        } else {
            0.45
        },
        validation_note: "Balanced markup heuristically; textual content preserved".into(),
    }))
}

pub fn repair_json_fragment(client: &LlmClient, data: &[u8]) -> Result<Option<RepairArtifact>> {
    let text = String::from_utf8_lossy(data);
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return Ok(None);
    }

    if serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
        return Ok(None);
    }

    if let Some(fixed) = complete_json_heuristic(trimmed) {
        if serde_json::from_str::<serde_json::Value>(&fixed).is_ok() {
            return Ok(Some(RepairArtifact {
                data: fixed.into_bytes(),
                extension: "json".into(),
                repair_kind: "json_balance".into(),
                confidence: 0.8,
                validation_note: "JSON validated after bracket completion".into(),
            }));
        }
    }

    let system = "You repair truncated JSON. Return ONLY valid JSON, no markdown.";
    let user = format!("Repair this truncated JSON:\n{}", truncate(trimmed, 8000));
    let fixed = block_on_chat(client, system, &user)?;
    serde_json::from_str::<serde_json::Value>(fixed.trim())
        .map_err(|e| LlmError::Parse(format!("LLM returned invalid JSON repair: {e}")))?;
    Ok(Some(RepairArtifact {
        data: fixed.trim().as_bytes().to_vec(),
        extension: "json".into(),
        repair_kind: "json_llm".into(),
        confidence: 0.7,
        validation_note: "JSON validated after LLM repair".into(),
    }))
}

pub fn repair_rtf_fragment(data: &[u8]) -> Option<RepairArtifact> {
    if !data.starts_with(br"{\rtf") {
        return None;
    }
    let text = String::from_utf8_lossy(data);
    let opens = text.chars().filter(|&c| c == '{').count();
    let closes = text.chars().filter(|&c| c == '}').count();
    if opens <= closes {
        return None;
    }
    let mut fixed = text.to_string();
    fixed.extend(std::iter::repeat('}').take(opens - closes));
    Some(RepairArtifact {
        data: fixed.into_bytes(),
        extension: "rtf".into(),
        repair_kind: "rtf_brace_balance".into(),
        confidence: 0.7,
        validation_note: "Balanced missing RTF closing braces".into(),
    })
}

pub fn repair_pdf_trailer(data: &[u8]) -> Option<RepairArtifact> {
    if !data.starts_with(b"%PDF-") || data.windows(5).any(|w| w == b"%%EOF") {
        return None;
    }
    let mut fixed = data.to_vec();
    fixed.extend_from_slice(b"\ntrailer\n<<>>\nstartxref\n0\n%%EOF\n");
    Some(RepairArtifact {
        data: fixed,
        extension: "pdf".into(),
        repair_kind: "pdf_trailer_heuristic".into(),
        confidence: 0.55,
        validation_note: "Appended minimal trailer/startxref/EOF; xref may still be incomplete"
            .into(),
    })
}

pub fn repair_zip_central_directory(data: &[u8]) -> Result<Option<RepairArtifact>> {
    if !data.starts_with(b"PK\x03\x04") || data.windows(4).any(|w| w == b"PK\x05\x06") {
        return Ok(None);
    }
    if data.len() < 30 {
        return Ok(None);
    }
    let name_len = u16::from_le_bytes([data[26], data[27]]) as usize;
    let extra_len = u16::from_le_bytes([data[28], data[29]]) as usize;
    let header_end = 30usize.saturating_add(name_len).saturating_add(extra_len);
    if header_end > data.len() {
        return Ok(None);
    }
    let name = String::from_utf8_lossy(&data[30..30 + name_len]).to_string();
    let payload = &data[header_end..];

    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file(
            if name.is_empty() {
                "recovered.bin"
            } else {
                &name
            },
            options,
        )
        .map_err(|e| LlmError::Zip(e.to_string()))?;
        zip.write_all(payload)
            .map_err(|e| LlmError::Zip(e.to_string()))?;
        zip.finish().map_err(|e| LlmError::Zip(e.to_string()))?;
    }

    Ok(Some(RepairArtifact {
        data: out.into_inner(),
        extension: "zip".into(),
        repair_kind: "zip_central_directory".into(),
        confidence: 0.65,
        validation_note: "Repacked local header payload into a new ZIP central directory".into(),
    }))
}

pub fn repair_sqlite_pages(data: &[u8]) -> Option<RepairArtifact> {
    if !data.starts_with(b"SQLite format 3\0") {
        return None;
    }
    if data.len() < 100 {
        return None;
    }
    let page_size = u16::from_be_bytes([data[16], data[17]]) as usize;
    let page_size = if page_size == 1 { 65536 } else { page_size };
    if !(512..=65536).contains(&page_size) || !page_size.is_power_of_two() {
        return None;
    }
    let aligned = data.len() / page_size * page_size;
    if aligned == 0 || aligned == data.len() {
        return None;
    }
    Some(RepairArtifact {
        data: data[..aligned].to_vec(),
        extension: "sqlite".into(),
        repair_kind: "sqlite_page_align".into(),
        confidence: 0.6,
        validation_note: format!("Trimmed to page boundary ({page_size} byte pages)"),
    })
}

pub fn write_artifact(
    output_dir: &Path,
    safe_base: &str,
    artifact: &RepairArtifact,
) -> Result<String> {
    let out_path = output_dir
        .join("repaired")
        .join(format!("{safe_base}_repaired.{}", artifact.extension));
    std::fs::write(&out_path, &artifact.data)?;
    Ok(out_path.display().to_string())
}

fn complete_json_heuristic(input: &str) -> Option<String> {
    let mut s = input.trim().to_string();
    if s.ends_with(',') {
        s.pop();
    }
    let quote_count = s.chars().filter(|&c| c == '"').count();
    if quote_count % 2 == 1 {
        s.push('"');
    }
    let square_diff =
        s.chars().filter(|&c| c == '[').count() - s.chars().filter(|&c| c == ']').count();
    let curly_diff =
        s.chars().filter(|&c| c == '{').count() - s.chars().filter(|&c| c == '}').count();
    s.extend(std::iter::repeat(']').take(square_diff));
    s.extend(std::iter::repeat('}').take(curly_diff));
    Some(s)
}

fn tags_look_balanced(text: &str) -> bool {
    let opens = text.matches('<').count();
    let closes = text.matches('>').count();
    opens == closes && !text.trim_end().ends_with('<')
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_truncated_json_with_balance() {
        let fixed = complete_json_heuristic(r#"{"name":"baize","items":[1,2"#).unwrap();
        assert!(serde_json::from_str::<serde_json::Value>(&fixed).is_ok());
    }

    #[test]
    fn repairs_rtf_missing_closing_brace() {
        let out = repair_rtf_fragment(br"{\rtf1\ansi hello").unwrap();
        assert!(String::from_utf8(out.data).unwrap().ends_with('}'));
    }

    #[test]
    fn repairs_pdf_with_minimal_trailer() {
        let out = repair_pdf_trailer(b"%PDF-1.4\n1 0 obj<<>>endobj\n").unwrap();
        assert!(out.data.windows(5).any(|w| w == b"%%EOF"));
    }

    #[test]
    fn detects_sqlite_page_alignment() {
        let mut data = vec![0u8; 1500];
        data[..16].copy_from_slice(b"SQLite format 3\0");
        data[16..18].copy_from_slice(&512u16.to_be_bytes());
        let out = repair_sqlite_pages(&data).unwrap();
        assert_eq!(out.data.len(), 1024);
    }
}
