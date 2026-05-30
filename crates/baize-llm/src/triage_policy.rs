use crate::pipeline::RecoveredBlob;

#[derive(Debug, Clone)]
pub struct TriageLlmPolicy {
    pub enabled: bool,
    pub large_file_bytes: u64,
    pub scenario: String,
}

pub fn should_name_with_llm(_blob: &RecoveredBlob, policy: &TriageLlmPolicy) -> bool {
    !policy.enabled || true
}

pub fn should_repair_with_llm(blob: &RecoveredBlob, policy: &TriageLlmPolicy) -> bool {
    if !policy.enabled {
        return true;
    }
    if blob.data.len() as u64 > policy.large_file_bytes {
        return false;
    }
    is_high_value_blob(blob)
}

pub fn should_type_correct_with_llm(blob: &RecoveredBlob, policy: &TriageLlmPolicy) -> bool {
    if !policy.enabled {
        return true;
    }
    is_high_value_blob(blob)
        && matches!(
            blob.file_type.as_str(),
            "zip" | "text" | "log" | "csv" | "json"
        )
}

pub fn should_extract_with_llm(blob: &RecoveredBlob, policy: &TriageLlmPolicy) -> bool {
    if !policy.enabled {
        return true;
    }
    blob.integrity == "truncated"
}

fn is_high_value_blob(blob: &RecoveredBlob) -> bool {
    blob.integrity != "carved" || blob.source == "text_like"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn blob(integrity: &str, source: &str, size: usize, file_type: &str) -> RecoveredBlob {
        RecoveredBlob {
            carve_id: 1,
            path: "\\carved\\a.bin".into(),
            output_path: PathBuf::from("a.bin"),
            extension: "bin".into(),
            file_type: file_type.into(),
            data: vec![0u8; size],
            integrity: integrity.into(),
            quality_score: Some(50),
            quality_reason: None,
            source: source.into(),
            corrected_file_type: None,
            corrected_extension: None,
            llm_summary: None,
        }
    }

    fn policy() -> TriageLlmPolicy {
        TriageLlmPolicy {
            enabled: true,
            large_file_bytes: 1024,
            scenario: "total_destruction".into(),
        }
    }

    #[test]
    fn large_carved_pdf_skips_repair() {
        let b = blob("carved", "magic", 2048, "pdf");
        assert!(!should_repair_with_llm(&b, &policy()));
    }

    #[test]
    fn truncated_json_keeps_repair() {
        let b = blob("truncated", "magic", 512, "json");
        assert!(should_repair_with_llm(&b, &policy()));
    }

    #[test]
    fn text_like_passes_repair_even_when_carved_integrity() {
        let b = blob("unknown", "text_like", 512, "text");
        assert!(should_repair_with_llm(&b, &policy()));
    }

    #[test]
    fn naming_always_allowed_when_triage_enabled() {
        let b = blob("carved", "magic", 10_000_000, "pdf");
        assert!(should_name_with_llm(&b, &policy()));
    }
}
