use super::types::Evidence;

/// Find UTF-8 and UTF-16 LE substring matches in raw bytes.
pub fn find_needles(data: &[u8], needles: &[String]) -> Vec<Evidence> {
    let mut evidence = Vec::new();
    for needle in needles {
        if needle.is_empty() {
            continue;
        }
        if let Some(offset) = find_substring(data, needle.as_bytes()) {
            evidence.push(Evidence::ByteMatch {
                needle: needle.clone(),
                offset: offset as u64,
            });
        }
        let utf16 = encode_utf16_le(needle);
        if let Some(offset) = find_substring(data, &utf16) {
            evidence.push(Evidence::ByteMatch {
                needle: needle.clone(),
                offset: offset as u64,
            });
        }
        let digits: String = needle.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() == 11 && digits != *needle {
            if let Some(offset) = find_substring(data, digits.as_bytes()) {
                evidence.push(Evidence::ByteMatch {
                    needle: digits.clone(),
                    offset: offset as u64,
                });
            }
            let utf16_digits = encode_utf16_le(&digits);
            if let Some(offset) = find_substring(data, &utf16_digits) {
                evidence.push(Evidence::ByteMatch {
                    needle: digits,
                    offset: offset as u64,
                });
            }
        }
    }
    evidence
}

pub fn path_keyword_hits(path: &str, keywords: &[String]) -> Vec<Evidence> {
    let path_l = path.to_ascii_lowercase();
    keywords
        .iter()
        .filter(|kw| !kw.is_empty() && path_l.contains(&kw.to_ascii_lowercase()))
        .map(|kw| Evidence::PathKeyword {
            keyword: kw.clone(),
        })
        .collect()
}

fn find_substring(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
}

fn encode_utf16_le(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect()
}

pub fn snippet_around(data: &[u8], offset: usize, max_chars: usize) -> String {
    let text = String::from_utf8_lossy(data);
    let char_offset = text
        .char_indices()
        .position(|(i, _)| i >= offset)
        .unwrap_or(0);
    let chars: Vec<char> = text.chars().collect();
    let start = char_offset.saturating_sub(max_chars);
    let end = (char_offset + max_chars).min(chars.len());
    chars[start..end].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_utf8_and_utf16_phone() {
        let phone = "13811223344";
        let mut data = Vec::new();
        data.extend_from_slice(b"prefix ");
        data.extend_from_slice(&encode_utf16_le(phone));
        let ev = find_needles(&data, &[phone.to_string()]);
        assert!(!ev.is_empty());
        assert!(ev.iter().any(|e| matches!(e, Evidence::ByteMatch { .. })));
    }
}
