use super::byte_match::{find_needles, snippet_around};
use super::types::{Evidence, SearchProfile};
use flate2::read::ZlibDecoder;
use std::io::Read;

const MAX_FLATE_STREAMS: usize = 32;
const FILTER_LOOKBACK: usize = 512;
const TJ_OPERAND_LOOKAHEAD: usize = 64;

/// Result of probing PDF bytes for text matches.
#[derive(Debug, Clone, Default)]
pub struct PdfProbeResult {
    pub evidence: Vec<Evidence>,
    pub snippet: Option<String>,
    pub encrypted: bool,
}

/// Whether metadata suggests a PDF candidate.
pub fn is_pdf_candidate(path: &str, file_type: Option<&str>) -> bool {
    let path_l = path.to_ascii_lowercase();
    if path_l.ends_with(".pdf") {
        return true;
    }
    if let Some(ft) = file_type {
        if ft.eq_ignore_ascii_case("pdf") {
            return true;
        }
    }
    false
}

/// True when raw bytes begin with a PDF header.
pub fn is_pdf_header(data: &[u8]) -> bool {
    data.starts_with(b"%PDF-")
}

/// Probe PDF bytes for needle matches via text operators and FlateDecode streams.
pub fn probe_pdf_bytes(
    data: &[u8],
    _path_hint: &str,
    profile: &SearchProfile,
    max_snippet_chars: usize,
) -> PdfProbeResult {
    if is_pdf_encrypted(data) {
        return PdfProbeResult {
            evidence: vec![Evidence::PdfEncrypted],
            snippet: None,
            encrypted: true,
        };
    }

    let needles_must = &profile.must_contain;
    let needles_should = &profile.should_contain;

    let mut evidence = Vec::new();
    let mut snippet_source: Option<Vec<u8>> = None;

    for (decoded, source) in collect_tj_strings(data) {
        append_needles_from_bytes(
            &decoded,
            needles_must,
            needles_should,
            source,
            &mut evidence,
            &mut snippet_source,
        );
    }

    append_flate_stream_hits(
        data,
        needles_must,
        needles_should,
        &mut evidence,
        &mut snippet_source,
    );

    if evidence.is_empty() {
        return raw_fallback(data, needles_must, needles_should, max_snippet_chars);
    }

    let snippet = snippet_source.map(|bytes| snippet_around(&bytes, 0, max_snippet_chars));
    PdfProbeResult {
        evidence,
        snippet,
        encrypted: false,
    }
}

/// Extract readable text from PDF bytes for candidate preview.
pub fn extract_pdf_preview_text(data: &[u8], max_chars: usize) -> Option<String> {
    if !is_pdf_header(data) {
        return None;
    }
    if is_pdf_encrypted(data) {
        return Some("(PDF is encrypted — text preview unavailable)".into());
    }
    let mut parts = Vec::new();
    for (decoded, _) in collect_tj_strings(data) {
        let text = pdf_bytes_to_readable(&decoded);
        if text.len() >= 2 {
            parts.push(text);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join(" ");
    Some(truncate_pdf_preview(&joined, max_chars))
}

fn pdf_bytes_to_readable(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|c| c.is_ascii_graphic() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn truncate_pdf_preview(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

pub fn is_pdf_encrypted(data: &[u8]) -> bool {
    let head = &data[..data.len().min(64 * 1024)];
    let tail_start = data.len().saturating_sub(8192);
    let tail = &data[tail_start..];
    has_encrypt_dict(head) || has_encrypt_dict(tail)
}

fn has_encrypt_dict(data: &[u8]) -> bool {
    let pat = b"/Encrypt";
    let mut i = 0;
    while i + pat.len() <= data.len() {
        if let Some(rel) = memchr::memmem::find(&data[i..], pat) {
            let abs = i + rel;
            let after = abs + pat.len();
            if after >= data.len() {
                return true;
            }
            match data[after] {
                b' ' | b'\n' | b'\r' | b'\t' | b'/' | b'<' => return true,
                _ => i = abs + 1,
            }
        } else {
            break;
        }
    }
    false
}

fn collect_tj_strings(data: &[u8]) -> Vec<(Vec<u8>, &'static str)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'(' {
            if let Some((decoded, end)) = parse_literal_string(data, i) {
                if is_tj_operand(data, end) {
                    out.push((decoded, "literal"));
                }
                i = end;
                continue;
            }
        } else if data[i] == b'<' && i + 1 < data.len() && data[i + 1] != b'<' {
            if let Some((decoded, end)) = parse_hex_string(data, i) {
                if is_tj_operand(data, end) {
                    out.push((decoded, "hex_literal"));
                }
                i = end;
                continue;
            }
        } else if data[i] == b'[' {
            if let Some((strings, end)) = parse_tj_array(data, i) {
                out.extend(strings);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn parse_literal_string(data: &[u8], start: usize) -> Option<(Vec<u8>, usize)> {
    if data.get(start)? != &b'(' {
        return None;
    }
    let mut out = Vec::new();
    let mut depth = 0;
    let mut i = start;
    while i < data.len() {
        let b = data[i];
        if b == b'(' {
            if depth > 0 {
                out.push(b);
            }
            depth += 1;
            i += 1;
            continue;
        }
        if b == b')' {
            depth -= 1;
            if depth == 0 {
                return Some((out, i + 1));
            }
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'\\' && i + 1 < data.len() {
            let next = data[i + 1];
            match next {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0c),
                b'(' | b')' | b'\\' => out.push(next),
                c if c.is_ascii_digit() => {
                    let mut oct = 0u32;
                    let mut j = i + 1;
                    let mut digits = 0;
                    while j < data.len() && digits < 3 && data[j].is_ascii_digit() {
                        oct = oct * 8 + (data[j] - b'0') as u32;
                        j += 1;
                        digits += 1;
                    }
                    out.push(oct as u8);
                    i = j;
                    continue;
                }
                _ => out.push(next),
            }
            i += 2;
            continue;
        }
        out.push(b);
        i += 1;
    }
    None
}

fn parse_hex_string(data: &[u8], start: usize) -> Option<(Vec<u8>, usize)> {
    if data.get(start)? != &b'<' {
        return None;
    }
    let mut i = start + 1;
    let mut nibbles = String::new();
    while i < data.len() {
        let b = data[i];
        if b == b'>' {
            if !nibbles.is_empty() {
                if nibbles.len() % 2 == 1 {
                    nibbles.push('0');
                }
                if let Ok(decoded) = hex::decode(&nibbles) {
                    return Some((decoded, i + 1));
                }
            }
            return None;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.is_ascii_hexdigit() {
            nibbles.push(b as char);
            i += 1;
            continue;
        }
        return None;
    }
    None
}

fn parse_tj_array(data: &[u8], start: usize) -> Option<(Vec<(Vec<u8>, &'static str)>, usize)> {
    if data.get(start)? != &b'[' {
        return None;
    }
    let mut i = start + 1;
    let mut strings = Vec::new();
    while i < data.len() {
        skip_pdf_whitespace_and_comments(data, &mut i);
        if i >= data.len() {
            return None;
        }
        if data[i] == b']' {
            i += 1;
            skip_pdf_whitespace_and_comments(data, &mut i);
            if starts_with_operator(data, i, b"TJ") {
                return Some((strings, i + 2));
            }
            return None;
        }
        if data[i] == b'(' {
            if let Some((decoded, end)) = parse_literal_string(data, i) {
                strings.push((decoded, "literal"));
                i = end;
                continue;
            }
            return None;
        }
        if data[i] == b'<' && i + 1 < data.len() && data[i + 1] != b'<' {
            if let Some((decoded, end)) = parse_hex_string(data, i) {
                strings.push((decoded, "hex_literal"));
                i = end;
                continue;
            }
            return None;
        }
        if data[i] == b'-' || data[i].is_ascii_digit() {
            i += 1;
            while i < data.len() && (data[i].is_ascii_digit() || data[i] == b'.') {
                i += 1;
            }
            continue;
        }
        return None;
    }
    None
}

fn is_tj_operand(data: &[u8], after_string: usize) -> bool {
    let mut i = after_string;
    skip_pdf_whitespace_and_comments(data, &mut i);
    if starts_with_operator(data, i, b"Tj") {
        return true;
    }
    let end = (after_string + TJ_OPERAND_LOOKAHEAD).min(data.len());
    let window = &data[after_string..end];
    window.windows(2).any(|w| w == b"Tj" || w == b"TJ")
}

fn skip_pdf_whitespace_and_comments(data: &[u8], i: &mut usize) {
    while *i < data.len() {
        let b = data[*i];
        if b.is_ascii_whitespace() {
            *i += 1;
            continue;
        }
        if b == b'%' {
            while *i < data.len() && data[*i] != b'\n' && data[*i] != b'\r' {
                *i += 1;
            }
            continue;
        }
        break;
    }
}

fn starts_with_operator(data: &[u8], i: usize, op: &[u8]) -> bool {
    if i + op.len() > data.len() {
        return false;
    }
    if &data[i..i + op.len()] != op {
        return false;
    }
    if i + op.len() < data.len() {
        let next = data[i + op.len()];
        return next.is_ascii_whitespace()
            || matches!(next, b'/' | b'(' | b'<' | b'[' | b']' | b'%');
    }
    true
}

fn append_flate_stream_hits(
    data: &[u8],
    must: &[String],
    should: &[String],
    evidence: &mut Vec<Evidence>,
    snippet_source: &mut Option<Vec<u8>>,
) {
    let mut i = 0;
    let mut stream_count = 0;
    while stream_count < MAX_FLATE_STREAMS && i < data.len() {
        let Some(rel) = memchr::memmem::find(&data[i..], b"stream") else {
            break;
        };
        let abs = i + rel;
        let lookback_start = abs.saturating_sub(FILTER_LOOKBACK);
        if !is_flate_stream(&data[lookback_start..abs]) {
            i = abs + 6;
            continue;
        }
        let content_start = stream_content_start(data, abs);
        let Some(end_rel) = memchr::memmem::find(&data[content_start..], b"endstream") else {
            break;
        };
        let content_end = content_start + end_rel;
        let stream_data = trim_stream_data(&data[content_start..content_end]);
        if let Ok(inflated) = inflate_flate(stream_data) {
            append_needles_from_bytes(
                &inflated,
                must,
                should,
                "flate_stream",
                evidence,
                snippet_source,
            );
        }
        stream_count += 1;
        i = content_end + 9;
    }
}

fn is_flate_stream(header: &[u8]) -> bool {
    memchr::memmem::find(header, b"/FlateDecode").is_some()
}

fn stream_content_start(data: &[u8], stream_pos: usize) -> usize {
    let mut i = stream_pos + b"stream".len();
    if data.get(i) == Some(&b'\r') {
        i += 1;
    }
    if data.get(i) == Some(&b'\n') {
        i += 1;
    }
    i
}

fn trim_stream_data(data: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = data.len();
    while start < end && data[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && data[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    &data[start..end]
}

fn inflate_flate(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

fn append_needles_from_bytes(
    data: &[u8],
    must: &[String],
    should: &[String],
    source: &str,
    evidence: &mut Vec<Evidence>,
    snippet_source: &mut Option<Vec<u8>>,
) {
    for needle in must.iter().chain(should.iter()) {
        if data.windows(needle.len()).any(|w| w == needle.as_bytes()) {
            evidence.push(Evidence::PdfTextMatch {
                needle: needle.clone(),
                source: source.to_string(),
            });
            if snippet_source.is_none() {
                *snippet_source = Some(data.to_vec());
            }
        }
    }
}

fn raw_fallback(
    data: &[u8],
    must: &[String],
    should: &[String],
    max_snippet_chars: usize,
) -> PdfProbeResult {
    let mut evidence = find_needles(data, must);
    evidence.extend(find_needles(data, should));
    let snippet = first_text_snippet(data, &evidence, max_snippet_chars);
    PdfProbeResult {
        evidence,
        snippet,
        encrypted: false,
    }
}

fn first_text_snippet(data: &[u8], evidence: &[Evidence], max_chars: usize) -> Option<String> {
    for ev in evidence {
        match ev {
            Evidence::ByteMatch { offset, .. } => {
                return Some(snippet_around(data, *offset as usize, max_chars));
            }
            Evidence::PdfTextMatch { needle, .. } => {
                if let Some(off) = find_needle_offset(data, needle) {
                    return Some(snippet_around(data, off, max_chars));
                }
            }
            _ => {}
        }
    }
    None
}

fn find_needle_offset(data: &[u8], needle: &str) -> Option<usize> {
    find_needles(data, &[needle.to_string()])
        .into_iter()
        .find_map(|e| match e {
            Evidence::ByteMatch { offset, .. } => Some(offset as usize),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_with_phone() -> SearchProfile {
        SearchProfile {
            must_contain: vec!["13811223344".into()],
            ..Default::default()
        }
    }

    fn build_stream_pdf(stream: &str) -> Vec<u8> {
        format!(
            "%PDF-1.4\n4 0 obj<</Length {}>>stream\n{stream}\nendstream\nendobj\n%%EOF\n",
            stream.len()
        )
        .into_bytes()
    }

    #[test]
    fn pdf_probe_finds_literal_tj() {
        let data = build_stream_pdf("BT /F1 12 Tf 100 700 Td (合同 13811223344) Tj ET");
        let result = probe_pdf_bytes(&data, r"\docs\contract.pdf", &profile_with_phone(), 80);
        assert!(!result.encrypted);
        assert!(result.evidence.iter().any(|e| matches!(
            e,
            Evidence::PdfTextMatch { needle, source } if needle == "13811223344" && source == "literal"
        )));
    }

    #[test]
    fn pdf_probe_finds_hex_literal_tj() {
        let data = build_stream_pdf("<3133383131323233333434> Tj");
        let result = probe_pdf_bytes(&data, r"\docs\contract.pdf", &profile_with_phone(), 80);
        assert!(result.evidence.iter().any(|e| matches!(
            e,
            Evidence::PdfTextMatch { needle, source } if needle == "13811223344" && source == "hex_literal"
        )));
    }

    #[test]
    fn pdf_probe_detects_encrypt_and_skips() {
        let data = br#"%PDF-1.4
1 0 obj<</Encrypt 2 0 R>>endobj
4 0 obj<</Length 10>>stream
(13811223344) Tj
endstream
endobj
"#
        .to_vec();
        let result = probe_pdf_bytes(&data, r"\secret.pdf", &profile_with_phone(), 80);
        assert!(result.encrypted);
        assert!(result.evidence.iter().any(|e| matches!(e, Evidence::PdfEncrypted)));
        assert!(!result.evidence.iter().any(|e| matches!(e, Evidence::PdfTextMatch { .. })));
    }

    #[test]
    fn is_pdf_candidate_by_extension() {
        assert!(is_pdf_candidate(r"\docs\a.pdf", None));
        assert!(is_pdf_candidate(r"\docs\b", Some("pdf")));
        assert!(!is_pdf_candidate(r"\docs\c.docx", None));
    }

    #[test]
    fn raw_bytes_miss_literal_in_binary_wrapper() {
        let data = b"not a pdf but contains 13811223344 in plain";
        let profile = profile_with_phone();
        let ev = find_needles(data, &profile.must_contain);
        assert!(!ev.is_empty());
    }
}
