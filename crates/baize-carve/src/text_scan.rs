use crate::error::Result;
use crate::quality::{printable_ratio, score_text_like_blob};
use crate::scanner::CarvedBlob;
use baize_io::BlockDevice;

const TEXT_CHUNK_SIZE: usize = 1024 * 1024;
const MIN_TEXT_REGION: usize = 48;
const MAX_TEXT_REGION: usize = 1024 * 1024;

#[derive(Debug, Clone)]
struct TextRegion {
    offset: u64,
    data: Vec<u8>,
}

pub fn scan_text_like_regions<D: BlockDevice>(
    device: &mut D,
    existing: &[CarvedBlob],
) -> Result<Vec<CarvedBlob>> {
    let image_len = device.total_sectors() * device.sector_size();
    let mut offset = 0u64;
    let mut pending: Option<TextRegion> = None;
    let mut regions = Vec::new();

    while offset < image_len {
        let read_len = (TEXT_CHUNK_SIZE as u64).min(image_len - offset) as usize;
        let mut buf = vec![0u8; read_len];
        device.read_bytes(offset, &mut buf)?;

        let mut idx = 0usize;
        while idx < buf.len() {
            while idx < buf.len() && !is_text_byte(buf[idx]) {
                idx += 1;
            }
            let start = idx;
            while idx < buf.len() && is_text_byte(buf[idx]) {
                idx += 1;
            }
            let end = idx;
            if end > start {
                append_run(
                    &mut pending,
                    &mut regions,
                    offset + start as u64,
                    &buf[start..end],
                );
            }
        }

        if let Some(region) = pending.take() {
            if offset + read_len as u64 >= region.offset + region.data.len() as u64 {
                pending = Some(region);
            } else {
                push_region(region, &mut regions);
            }
        }

        offset += read_len as u64;
    }

    if let Some(region) = pending {
        push_region(region, &mut regions);
    }

    let mut blobs = Vec::new();
    for region in regions {
        if region.data.len() < MIN_TEXT_REGION {
            continue;
        }
        if overlaps_existing(region.offset, region.data.len() as u64, existing) {
            continue;
        }
        let ratio = printable_ratio(&region.data);
        if ratio < 85 {
            continue;
        }
        let (file_type, extension) = classify_text(&region.data);
        let qa = score_text_like_blob(&region.data, file_type);
        blobs.push(CarvedBlob {
            disk_offset: region.offset,
            size: region.data.len() as u64,
            file_type: file_type.to_string(),
            extension: extension.to_string(),
            integrity: "unknown".into(),
            quality_score: Some(qa.score),
            quality_reason: Some(qa.reason),
            source: "text_like".into(),
        });
    }

    Ok(blobs)
}

fn append_run(
    pending: &mut Option<TextRegion>,
    regions: &mut Vec<TextRegion>,
    offset: u64,
    bytes: &[u8],
) {
    if bytes.is_empty() {
        return;
    }

    if let Some(region) = pending.as_mut() {
        let expected = region.offset + region.data.len() as u64;
        if offset <= expected + 16 && region.data.len() < MAX_TEXT_REGION {
            let gap = offset.saturating_sub(expected) as usize;
            region
                .data
                .extend(std::iter::repeat(b'\n').take(gap.min(16)));
            let remaining = MAX_TEXT_REGION.saturating_sub(region.data.len());
            region
                .data
                .extend_from_slice(&bytes[..bytes.len().min(remaining)]);
            return;
        }
    }

    if let Some(region) = pending.take() {
        push_region(region, regions);
    }
    pending.replace(TextRegion {
        offset,
        data: bytes[..bytes.len().min(MAX_TEXT_REGION)].to_vec(),
    });
}

fn push_region(region: TextRegion, regions: &mut Vec<TextRegion>) {
    if region.data.len() >= MIN_TEXT_REGION {
        regions.push(region);
    }
}

fn is_text_byte(b: u8) -> bool {
    b == b'\n' || b == b'\r' || b == b'\t' || (32..=126).contains(&b)
}

fn classify_text(data: &[u8]) -> (&'static str, &'static str) {
    let text = String::from_utf8_lossy(data);
    let trimmed = text.trim_start();
    if looks_like_json(trimmed) {
        return ("json", "json");
    }
    if looks_like_csv(&text) {
        return ("csv", "csv");
    }
    if looks_like_log(&text) {
        return ("log", "log");
    }
    ("text", "txt")
}

fn looks_like_json(s: &str) -> bool {
    (s.starts_with('{') && s.contains(':')) || (s.starts_with('[') && s.contains('{'))
}

fn looks_like_csv(s: &str) -> bool {
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).take(4).collect();
    lines.len() >= 2 && lines.iter().all(|l| l.matches(',').count() >= 2)
}

fn looks_like_log(s: &str) -> bool {
    s.lines().take(8).any(|line| {
        let upper = line.to_ascii_uppercase();
        upper.contains(" INFO ")
            || upper.contains(" WARN ")
            || upper.contains(" ERROR ")
            || upper.starts_with("INFO ")
            || upper.starts_with("WARN ")
            || upper.starts_with("ERROR ")
    })
}

fn overlaps_existing(offset: u64, size: u64, existing: &[CarvedBlob]) -> bool {
    existing.iter().any(|b| {
        let a_end = offset.saturating_add(size);
        let b_end = b.disk_offset.saturating_add(b.size);
        offset < b_end && b.disk_offset < a_end
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use baize_io::ImageReader;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn finds_plain_log_without_magic() {
        let mut tmp = NamedTempFile::new().unwrap();
        let mut data = vec![0u8; 8192];
        let log = b"2026-05-26 INFO starting layer3 harness\n2026-05-26 WARN fragmented input\n2026-05-26 INFO finished recovery\n2026-05-26 INFO enough bytes for text scan\n";
        data[2048..2048 + log.len()].copy_from_slice(log);
        tmp.write_all(&data).unwrap();
        tmp.flush().unwrap();

        let mut dev = ImageReader::open(tmp.path()).unwrap();
        let blobs = scan_text_like_regions(&mut dev, &[]).unwrap();
        assert!(blobs
            .iter()
            .any(|b| b.file_type == "log" && b.disk_offset == 2048));
    }

    #[test]
    fn skips_regions_overlapping_magic_blobs() {
        let mut tmp = NamedTempFile::new().unwrap();
        let mut data = vec![0u8; 8192];
        let text = b"plain text that should be skipped because it overlaps an existing blob\nplain text that should be skipped because it overlaps an existing blob\n";
        data[1024..1024 + text.len()].copy_from_slice(text);
        tmp.write_all(&data).unwrap();
        tmp.flush().unwrap();

        let mut dev = ImageReader::open(tmp.path()).unwrap();
        let existing = vec![CarvedBlob {
            disk_offset: 1000,
            size: 512,
            file_type: "pdf".into(),
            extension: "pdf".into(),
            integrity: "carved".into(),
            quality_score: Some(90),
            quality_reason: Some("test".into()),
            source: "magic".into(),
        }];
        let blobs = scan_text_like_regions(&mut dev, &existing).unwrap();
        assert!(blobs.is_empty());
    }
}
