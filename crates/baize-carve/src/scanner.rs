use crate::error::Result;
use crate::quality::score_magic_blob;
use crate::signatures::{builtin_signatures, primary_extension, FileSignature};
use crate::size::detect_size;
use crate::text_scan::scan_text_like_regions;
use baize_io::{BlockDevice, RegionKind, ScanProgress};
use memchr::memmem;
use serde::{Deserialize, Serialize};

const CHUNK_SIZE: usize = 1024 * 1024;
const MAX_READ_AHEAD: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarvedBlob {
    pub disk_offset: u64,
    pub size: u64,
    pub file_type: String,
    pub extension: String,
    pub integrity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_score: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_reason: Option<String>,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone)]
struct Candidate {
    offset: u64,
    size: u64,
    sig_id: String,
    extension: String,
    integrity: String,
    quality_score: u8,
    quality_reason: String,
}

pub fn scan_device<D: BlockDevice>(device: &mut D) -> Result<Vec<CarvedBlob>> {
    scan_device_with_progress(device, None)
}

pub fn scan_device_with_progress<D: BlockDevice>(
    device: &mut D,
    progress: Option<&dyn ScanProgress>,
) -> Result<Vec<CarvedBlob>> {
    let image_len = device.total_sectors() * device.sector_size();
    if let Some(p) = progress {
        p.on_bytes(0, image_len);
    }
    let signatures = builtin_signatures();
    let max_magic = signatures
        .iter()
        .map(|s| s.magic.len() + s.magic_offset)
        .max()
        .unwrap_or(16);

    let mut candidates = Vec::new();
    let mut offset = 0u64;
    let mut prev_tail = Vec::new();

    while offset < image_len {
        let read_len = (CHUNK_SIZE as u64).min(image_len - offset) as usize;
        let mut buf = vec![0u8; read_len + prev_tail.len()];
        let tail_len = prev_tail.len();
        if tail_len > 0 {
            buf[..tail_len].copy_from_slice(&prev_tail);
        }
        device.read_bytes(offset, &mut buf[tail_len..])?;

        let scanned_end = offset.saturating_add(read_len as u64);
        if let Some(p) = progress {
            p.on_bytes(scanned_end, image_len);
            p.on_region(offset, scanned_end, RegionKind::Scanned);
        }

        let window_base = offset.saturating_sub(tail_len as u64);
        for sig in signatures {
            find_matches(&buf, window_base, image_len, sig, device, &mut candidates, progress)?;
        }

        prev_tail = if read_len > max_magic {
            buf[read_len + tail_len - max_magic..].to_vec()
        } else {
            buf[tail_len..].to_vec()
        };
        offset += read_len as u64;
    }

    let mut blobs = dedupe_candidates(candidates);
    if let Some(p) = progress {
        p.on_bytes(image_len, image_len);
    }
    let mut text_blobs = scan_text_like_regions(device, &blobs)?;
    blobs.append(&mut text_blobs);
    blobs.sort_by_key(|b| b.disk_offset);
    Ok(blobs)
}

fn find_matches<D: BlockDevice>(
    buf: &[u8],
    window_base: u64,
    image_len: u64,
    sig: &FileSignature,
    device: &mut D,
    out: &mut Vec<Candidate>,
    progress: Option<&dyn ScanProgress>,
) -> Result<()> {
    let finder = memmem::Finder::new(sig.magic);
    let mut search_from = sig.magic_offset;
    while search_from <= buf.len().saturating_sub(sig.magic.len()) {
        let slice = &buf[search_from..];
        let Some(rel) = finder.find(slice) else {
            break;
        };
        let hit = search_from + rel;
        let _abs_offset = window_base + hit as u64;
        if hit >= sig.magic_offset {
            let record_start = hit - sig.magic_offset;
            let abs_record = window_base + record_start as u64;
            if let Ok(()) = try_add_candidate(device, abs_record, image_len, sig, out, progress) {
                // ok
            }
        }
        search_from = hit + 1;
    }
    Ok(())
}

fn try_add_candidate<D: BlockDevice>(
    device: &mut D,
    offset: u64,
    image_len: u64,
    sig: &FileSignature,
    out: &mut Vec<Candidate>,
    progress: Option<&dyn ScanProgress>,
) -> Result<()> {
    let read_len = MAX_READ_AHEAD.min(sig.max_size).min(image_len - offset) as usize;
    if read_len < sig.min_size as usize {
        return Ok(());
    }
    let mut data = vec![0u8; read_len];
    if device.read_bytes(offset, &mut data).is_err() {
        return Ok(());
    }
    let (size, integrity) = match detect_size(&data, sig, image_len, offset) {
        Ok(v) => v,
        Err(_) => return Ok(()),
    };
    let sample_len = (size as usize).min(data.len());
    let quality = score_magic_blob(&data[..sample_len], sig.id, integrity);
    if let Some(p) = progress {
        p.on_region(offset, offset.saturating_add(size), RegionKind::Indexed);
    }
    out.push(Candidate {
        offset,
        size,
        sig_id: sig.id.to_string(),
        extension: primary_extension(sig).to_string(),
        integrity: integrity.to_string(),
        quality_score: quality.score,
        quality_reason: quality.reason,
    });
    Ok(())
}

fn dedupe_candidates(candidates: Vec<Candidate>) -> Vec<CarvedBlob> {
    let mut sorted = candidates;
    sorted.sort_by_key(|c| (c.offset, c.size));
    let mut out: Vec<CarvedBlob> = Vec::new();

    for c in sorted {
        let overlaps = out
            .iter()
            .any(|existing| ranges_overlap(existing.disk_offset, existing.size, c.offset, c.size));
        if overlaps {
            continue;
        }
        out.push(CarvedBlob {
            disk_offset: c.offset,
            size: c.size,
            file_type: c.sig_id,
            extension: c.extension,
            integrity: c.integrity,
            quality_score: Some(c.quality_score),
            quality_reason: Some(c.quality_reason),
            source: "magic".into(),
        });
    }

    out.sort_by_key(|b| b.disk_offset);
    out
}

fn ranges_overlap(a_off: u64, a_len: u64, b_off: u64, b_len: u64) -> bool {
    let a_end = a_off.saturating_add(a_len);
    let b_end = b_off.saturating_add(b_len);
    a_off < b_end && b_off < a_end
}

#[cfg(test)]
mod tests {
    use super::*;
    use baize_io::ImageReader;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn finds_embedded_pdf() {
        let mut tmp = NamedTempFile::new().unwrap();
        let mut data = vec![0u8; 8192];
        let pdf = b"%PDF-1.4\nhello world padding for min size requirement\n%%EOF\n";
        data[4096..4096 + pdf.len()].copy_from_slice(pdf);
        tmp.write_all(&data).unwrap();
        tmp.flush().unwrap();

        let mut dev = ImageReader::open(tmp.path()).unwrap();
        let blobs = scan_device(&mut dev).unwrap();
        assert!(blobs
            .iter()
            .any(|b| b.file_type == "pdf" && b.disk_offset == 4096));
    }
}
