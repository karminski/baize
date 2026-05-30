use super::types::SearchProfile;
use crate::Result;
use baize_llm::LlmClient;

/// Parse user clues into a search profile (LLM optional, rules always applied).
/// `digest_json` is an optional compact scan summary (&lt;2KB), never a full file list.
pub fn parse_profile(
    clues: &str,
    llm: Option<&LlmClient>,
    enable_llm: bool,
    digest_json: Option<&str>,
) -> Result<SearchProfile> {
    let mut profile = if enable_llm {
        if let Some(client) = llm {
            match baize_llm::parse_search_profile(client, clues, digest_json) {
                Ok(p) => from_llm_json(p),
                Err(_) => rule_parse_profile(clues),
            }
        } else {
            rule_parse_profile(clues)
        }
    } else {
        rule_parse_profile(clues)
    };
    merge_rule_signals(clues, &mut profile);
    Ok(profile)
}

fn from_llm_json(p: baize_llm::SearchProfileJson) -> SearchProfile {
    SearchProfile {
        description: p.description,
        doc_kinds: p.doc_kinds,
        must_contain: p.must_contain,
        should_contain: p.should_contain,
        extensions: p.extensions,
        size_range: None,
        modified_after: None,
        file_probe_limit: p.file_probe_limit_bytes,
    }
}

fn rule_parse_profile(clues: &str) -> SearchProfile {
    let lower = clues.to_lowercase();
    let mut profile = SearchProfile {
        description: clues.trim().to_string(),
        ..Default::default()
    };

    for kw in ["合同", "contract", "agreement", "协议"] {
        if lower.contains(kw) {
            profile.doc_kinds.push(if kw == "contract" || kw == "agreement" {
                "contract".into()
            } else {
                kw.to_string()
            });
        }
    }

    for ext in ["pdf", "docx", "doc", "xlsx", "txt"] {
        if lower.contains(&format!(".{ext}")) || lower.contains(ext) {
            profile.extensions.push(ext.into());
        }
    }

    if profile.doc_kinds.iter().any(|k| k.contains("合同") || k == "contract")
        && profile.extensions.is_empty()
    {
        profile.extensions.extend(["pdf", "docx", "doc"].iter().map(|s| (*s).into()));
    }

    profile.file_probe_limit = extract_file_probe_limit(clues);

    profile
}

fn merge_rule_signals(clues: &str, profile: &mut SearchProfile) {
    extract_phones(clues, profile);

    let lower = clues.to_lowercase();
    for kw in ["合同", "contract"] {
        if lower.contains(kw) && !profile.should_contain.contains(&kw.to_string()) {
            profile.should_contain.push(kw.to_string());
        }
    }

    if profile.doc_kinds.is_empty() {
        for kw in ["合同", "contract", "协议"] {
            if lower.contains(kw) {
                profile.doc_kinds.push(kw.to_string());
            }
        }
    }

    if profile.file_probe_limit.is_none() {
        profile.file_probe_limit = extract_file_probe_limit(clues);
    }
}

/// Parse size hints like `5MB`, `2M`, `500KB`, `3兆` into byte limit.
pub fn extract_file_probe_limit(clues: &str) -> Option<usize> {
    let lower = clues.to_ascii_lowercase();
    let mut best: Option<usize> = None;

    for (unit, mult) in [
        ("mb", 1024 * 1024),
        ("m", 1024 * 1024),
        ("兆", 1024 * 1024),
        ("kb", 1024),
        ("k", 1024),
    ] {
        let mut start = 0;
        while let Some(idx) = lower[start..].find(unit) {
            let abs = start + idx;
            let num_start = lower[..abs]
                .trim_end()
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();
            if let Ok(n) = num_start.parse::<f64>() {
                if n > 0.0 {
                    let bytes = (n * mult as f64) as usize;
                    best = Some(best.map_or(bytes, |b| b.max(bytes)));
                }
            }
            start = abs + unit.len();
        }
    }

    best
}

/// Backward-compatible alias for [`extract_file_probe_limit`].
#[allow(dead_code)]
pub fn extract_office_probe_limit(clues: &str) -> Option<usize> {
    extract_file_probe_limit(clues)
}

fn extract_phones(clues: &str, profile: &mut SearchProfile) {
    let bytes = clues.as_bytes();
    let mut i = 0;
    while i + 11 <= bytes.len() {
        if bytes[i] == b'1' && bytes[i + 1].is_ascii_digit() {
            let slice = &bytes[i..i + 11];
            if slice.iter().all(|b| b.is_ascii_digit()) && slice[1] >= b'3' {
                let phone = String::from_utf8_lossy(slice).into_owned();
                if !profile.must_contain.contains(&phone) {
                    profile.must_contain.push(phone);
                }
                i += 11;
                continue;
            }
        }
        i += 1;
    }
    let digits: String = clues.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 11 {
        for window in digits.as_bytes().windows(11) {
            if window[0] == b'1' && window[1] >= b'3' && window.iter().all(|b| b.is_ascii_digit()) {
                let phone = String::from_utf8_lossy(window).into_owned();
                if !profile.must_contain.contains(&phone) {
                    profile.must_contain.push(phone);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_extracts_phone_and_contract() {
        let mut p = rule_parse_profile("合同 手机号13811223344");
        merge_rule_signals("合同 手机号13811223344", &mut p);
        assert!(p.doc_kinds.iter().any(|k| k.contains("合同")));
        assert!(p.must_contain.contains(&"13811223344".to_string()));
    }

    #[test]
    fn extract_file_probe_mb_from_clues() {
        assert_eq!(
            extract_file_probe_limit("Word 合同 大概 5MB"),
            Some(5 * 1024 * 1024)
        );
        assert_eq!(
            extract_file_probe_limit("xlsx 3兆"),
            Some(3 * 1024 * 1024)
        );
        assert_eq!(
            extract_office_probe_limit("pdf 8MB"),
            Some(8 * 1024 * 1024)
        );
    }
}
