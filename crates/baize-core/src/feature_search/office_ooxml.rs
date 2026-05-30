use super::byte_match::{find_needles, snippet_around};
use super::types::{Evidence, SearchProfile};
use std::io::{Cursor, Read};

const ZIP_LOCAL_MAGIC: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];

/// Result of probing OOXML bytes for text matches.
#[derive(Debug, Clone, Default)]
pub struct OoxmlProbeResult {
    pub evidence: Vec<Evidence>,
    pub snippet: Option<String>,
}

/// Whether metadata suggests an Office Open XML candidate.
pub fn is_ooxml_candidate(path: &str, file_type: Option<&str>) -> bool {
    let path_l = path.to_ascii_lowercase();
    if path_l.ends_with(".docx") || path_l.ends_with(".xlsx") {
        return true;
    }
    if let Some(ft) = file_type {
        let ft_l = ft.to_ascii_lowercase();
        if ft_l == "docx" || ft_l == "xlsx" {
            return true;
        }
    }
    false
}

/// True when raw bytes begin with a ZIP local file header.
pub fn is_ooxml_zip(data: &[u8]) -> bool {
    data.len() >= 4 && data[..4] == ZIP_LOCAL_MAGIC
}

fn ooxml_kind(path_hint: &str) -> Option<OoxmlKind> {
    let path_l = path_hint.to_ascii_lowercase();
    if path_l.ends_with(".xlsx") {
        return Some(OoxmlKind::Xlsx);
    }
    if path_l.ends_with(".docx") {
        return Some(OoxmlKind::Docx);
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OoxmlKind {
    Docx,
    Xlsx,
}

fn entry_matches(kind: OoxmlKind, name: &str) -> bool {
    let n = name.trim_start_matches('/');
    match kind {
        OoxmlKind::Docx => {
            n == "word/document.xml"
                || n.starts_with("word/header")
                || n.starts_with("word/footer")
        }
        OoxmlKind::Xlsx => {
            n == "xl/sharedStrings.xml" || n.starts_with("xl/worksheets/sheet")
        }
    }
}

/// Probe decompressed OOXML parts for needle matches; falls back to raw bytes on ZIP failure.
pub fn probe_ooxml_bytes(
    data: &[u8],
    path_hint: &str,
    profile: &SearchProfile,
    max_snippet_chars: usize,
) -> OoxmlProbeResult {
    let needles_must = &profile.must_contain;
    let needles_should = &profile.should_contain;

    if !is_ooxml_zip(data) {
        return raw_fallback(data, needles_must, needles_should, max_snippet_chars);
    }

    let kind = ooxml_kind(path_hint).unwrap_or(OoxmlKind::Docx);
    let mut archive = match zip::ZipArchive::new(Cursor::new(data)) {
        Ok(a) => a,
        Err(_) => return raw_fallback(data, needles_must, needles_should, max_snippet_chars),
    };

    let mut evidence = Vec::new();
    let mut snippet_source: Option<(Vec<u8>, usize)> = None;

    for i in 0..archive.len() {
        let mut file = match archive.by_index(i) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let name = file.name().to_string();
        if !entry_matches(kind, &name) {
            continue;
        }
        let mut xml = Vec::new();
        if file.read_to_end(&mut xml).is_err() {
            continue;
        }

        for needle in needles_must {
            if let Some(ev) = match_needles_in_part(&xml, needle, &name) {
                evidence.extend(ev);
                if snippet_source.is_none() {
                    if let Some(off) = find_needle_offset(&xml, needle) {
                        snippet_source = Some((xml.clone(), off));
                    }
                }
            }
        }
        for needle in needles_should {
            if let Some(ev) = match_needles_in_part(&xml, needle, &name) {
                evidence.extend(ev);
            }
        }
    }

    if evidence.is_empty() {
        return raw_fallback(data, needles_must, needles_should, max_snippet_chars);
    }

    let snippet = snippet_source.map(|(xml, off)| snippet_around(&xml, off, max_snippet_chars));

    OoxmlProbeResult { evidence, snippet }
}

/// Extract readable plain text from docx/xlsx bytes for candidate preview (no search needles required).
pub fn extract_ooxml_preview_text(
    data: &[u8],
    path_hint: &str,
    max_chars: usize,
) -> Option<String> {
    if !is_ooxml_zip(data) {
        return None;
    }
    let kind = ooxml_kind(path_hint).unwrap_or(OoxmlKind::Docx);
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    let mut chunks = Vec::new();

    for i in 0..archive.len() {
        let mut file = archive.by_index(i).ok()?;
        let name = file.name().to_string();
        if !entry_matches(kind, &name) {
            continue;
        }
        let mut xml = Vec::new();
        if file.read_to_end(&mut xml).is_err() {
            continue;
        }
        let text = ooxml_xml_to_plain(&xml);
        if text.trim().is_empty() {
            continue;
        }
        chunks.push(format!("[{name}]\n{text}"));
    }

    if chunks.is_empty() {
        return None;
    }
    Some(truncate_chars(&chunks.join("\n\n"), max_chars))
}

fn ooxml_xml_to_plain(xml: &[u8]) -> String {
    let raw = String::from_utf8_lossy(xml);
    let mut out = String::new();
    let mut rest = raw.as_ref();
    while let Some(open) = rest.find('<') {
        if open > 0 {
            rest = &rest[open..];
        }
        let Some(close) = rest.find('>') else {
            break;
        };
        let tag_body = &rest[1..close];
        let tag_name = tag_body.split_whitespace().next().unwrap_or("");
        let is_text_tag =
            tag_name == "w:t" || tag_name == "t" || tag_name.ends_with(":t");
        rest = &rest[close + 1..];
        if !is_text_tag {
            continue;
        }
        let Some(next_open) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        if next_open > 0 {
            out.push_str(&rest[..next_open]);
            out.push(' ');
        }
        rest = &rest[next_open..];
    }
    collapse_ws(&out)
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn match_needles_in_part(xml: &[u8], needle: &str, part: &str) -> Option<Vec<Evidence>> {
    let raw = find_needles(xml, &[needle.to_string()]);
    if raw.is_empty() {
        return None;
    }
    Some(
        raw.into_iter()
            .map(|e| match e {
                Evidence::ByteMatch { needle, .. } => Evidence::OfficeTextMatch {
                    needle,
                    part: part.to_string(),
                },
                other => other,
            })
            .collect(),
    )
}

fn find_needle_offset(data: &[u8], needle: &str) -> Option<usize> {
    find_needles(data, &[needle.to_string()])
        .into_iter()
        .find_map(|e| match e {
            Evidence::ByteMatch { offset, .. } => Some(offset as usize),
            _ => None,
        })
}

fn raw_fallback(
    data: &[u8],
    must: &[String],
    should: &[String],
    max_snippet_chars: usize,
) -> OoxmlProbeResult {
    let mut evidence = find_needles(data, must);
    evidence.extend(find_needles(data, should));
    let snippet = first_text_snippet(data, &evidence, max_snippet_chars);
    OoxmlProbeResult { evidence, snippet }
}

fn first_text_snippet(
    data: &[u8],
    evidence: &[Evidence],
    max_chars: usize,
) -> Option<String> {
    for ev in evidence {
        match ev {
            Evidence::ByteMatch { offset, .. } => {
                return Some(snippet_around(data, *offset as usize, max_chars));
            }
            Evidence::OfficeTextMatch { needle, .. } => {
                if let Some(off) = find_needle_offset(data, needle) {
                    return Some(snippet_around(data, off, max_chars));
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn write_zip_entry(
        zip: &mut ZipWriter<Cursor<Vec<u8>>>,
        name: &str,
        content: &[u8],
        stored: bool,
    ) {
        let options = if stored {
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
        } else {
            SimpleFileOptions::default()
        };
        zip.start_file(name, options).unwrap();
        zip.write_all(content).unwrap();
    }

    fn minimal_docx_xml(text: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:document>"#
        )
    }

    fn build_docx(text: &str, deflate: bool) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(cursor);
        write_zip_entry(
            &mut zip,
            "[Content_Types].xml",
            br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
            true,
        );
        write_zip_entry(
            &mut zip,
            "word/document.xml",
            minimal_docx_xml(text).as_bytes(),
            !deflate,
        );
        zip.finish().unwrap().into_inner()
    }

    fn minimal_xlsx_shared_strings(text: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>{text}</t></si></sst>"#
        )
    }

    fn build_xlsx(text: &str) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(cursor);
        write_zip_entry(
            &mut zip,
            "[Content_Types].xml",
            br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
            true,
        );
        write_zip_entry(
            &mut zip,
            "xl/sharedStrings.xml",
            minimal_xlsx_shared_strings(text).as_bytes(),
            false,
        );
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn raw_bytes_miss_deflated_docx_phone() {
        let data = build_docx("13811223344", true);
        let ev = find_needles(&data, &["13811223344".into()]);
        assert!(ev.is_empty());
    }

    #[test]
    fn ooxml_probe_finds_docx_phone_deflated() {
        let data = build_docx("合同 13811223344", true);
        let profile = SearchProfile {
            must_contain: vec!["13811223344".into()],
            ..Default::default()
        };
        let result = probe_ooxml_bytes(&data, r"\docs\contract.docx", &profile, 80);
        assert!(result
            .evidence
            .iter()
            .any(|e| matches!(e, Evidence::OfficeTextMatch { needle, part } if needle == "13811223344" && part.contains("document.xml"))));
        assert!(result.snippet.is_some());
    }

    #[test]
    fn ooxml_probe_finds_xlsx_shared_strings() {
        let data = build_xlsx("13811223344");
        let profile = SearchProfile {
            must_contain: vec!["13811223344".into()],
            ..Default::default()
        };
        let result = probe_ooxml_bytes(&data, r"\docs\ledger.xlsx", &profile, 80);
        assert!(result.evidence.iter().any(|e| matches!(
            e,
            Evidence::OfficeTextMatch { part, .. } if part.contains("sharedStrings")
        )));
    }

    #[test]
    fn truncated_zip_does_not_panic() {
        let data = build_docx("13811223344", true);
        let truncated = &data[..data.len() / 2];
        let profile = SearchProfile {
            must_contain: vec!["13811223344".into()],
            ..Default::default()
        };
        let _ = probe_ooxml_bytes(truncated, r"\docs\broken.docx", &profile, 80);
    }

    #[test]
    fn extract_ooxml_preview_text_finds_body() {
        let data = build_docx("劳动合同 13812345678", true);
        let text = extract_ooxml_preview_text(&data, r"\合同\a.docx", 500).unwrap();
        assert!(text.contains("13812345678"));
        assert!(text.contains("劳动合同"));
    }

    #[test]
    fn is_ooxml_candidate_by_extension() {
        assert!(is_ooxml_candidate(r"\docs\a.docx", None));
        assert!(is_ooxml_candidate(r"\docs\b.xlsx", Some("xlsx")));
        assert!(!is_ooxml_candidate(r"\docs\c.pdf", None));
    }
}
