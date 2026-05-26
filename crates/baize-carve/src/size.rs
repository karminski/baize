use crate::error::{CarveError, Result};
use crate::signatures::{FileSignature, SizeDetector};

pub fn detect_size(
    data: &[u8],
    sig: &FileSignature,
    image_len: u64,
    offset: u64,
) -> Result<(u64, &'static str)> {
    let available = data.len() as u64;
    let max_by_image = image_len.saturating_sub(offset);
    let cap = sig.max_size.min(available).min(max_by_image);

    let (size, integrity) = match sig.detector {
        SizeDetector::PdfEof => detect_pdf_eof(data, cap),
        SizeDetector::JpegEoi => detect_jpeg_eoi(data, cap),
        SizeDetector::PngIend => detect_png_iend(data, cap),
        SizeDetector::ZipEocd => detect_zip(data, cap),
        SizeDetector::GifTrailer => detect_gif(data, cap),
        SizeDetector::PeHeader => detect_pe(data, cap),
        SizeDetector::RtfCap => (cap.min(512 * 1024), "unknown"),
        SizeDetector::FixedCap => (cap, "unknown"),
    };

    if size < sig.min_size {
        return Err(CarveError::InvalidParams(format!(
            "detected size {size} below min {}",
            sig.min_size
        )));
    }

    Ok((size, integrity))
}

fn detect_pdf_eof(data: &[u8], cap: u64) -> (u64, &'static str) {
    let search = &data[..cap.min(data.len() as u64) as usize];
    if let Some(pos) = search.windows(5).rposition(|w| w == b"%%EOF") {
        let end = pos + 5;
        let integrity = if end >= search.len().saturating_sub(64) {
            "carved"
        } else {
            "truncated"
        };
        return (end as u64, integrity);
    }
    (cap, "truncated")
}

fn detect_jpeg_eoi(data: &[u8], cap: u64) -> (u64, &'static str) {
    let search = &data[..cap.min(data.len() as u64) as usize];
    if let Some(pos) = search.windows(2).rposition(|w| w == [0xFF, 0xD9]) {
        return ((pos + 2) as u64, "carved");
    }
    (cap, "truncated")
}

fn detect_png_iend(data: &[u8], cap: u64) -> (u64, &'static str) {
    let search = &data[..cap.min(data.len() as u64) as usize];
    if let Some(pos) = memchr::memmem::find(search, b"IEND") {
        if pos + 8 <= search.len() {
            return ((pos + 8) as u64, "carved");
        }
    }
    (cap, "truncated")
}

fn detect_zip(data: &[u8], cap: u64) -> (u64, &'static str) {
    let search = &data[..cap.min(data.len() as u64) as usize];
    // EOCD signature PK\x05\x06 — search from end
    if let Some(pos) = search.windows(4).rposition(|w| w == b"PK\x05\x06") {
        let end = pos + 22;
        if end <= search.len() {
            return (end as u64, "carved");
        }
    }
    // Fallback: first local header + declared compressed size (heuristic)
    if search.len() >= 30 {
        let comp_size = u32::from_le_bytes([search[18], search[19], search[20], search[21]]) as u64;
        let name_len = u16::from_le_bytes([search[26], search[27]]) as u64;
        let extra_len = u16::from_le_bytes([search[28], search[29]]) as u64;
        let est = 30 + name_len + extra_len + comp_size;
        if est > 0 && est <= cap {
            return (est.min(cap), "truncated");
        }
    }
    (cap.min(64 * 1024), "truncated")
}

fn detect_gif(data: &[u8], cap: u64) -> (u64, &'static str) {
    let search = &data[..cap.min(data.len() as u64) as usize];
    if let Some(pos) = search.iter().rposition(|&b| b == 0x3B) {
        return ((pos + 1) as u64, "carved");
    }
    (cap.min(512 * 1024), "truncated")
}

fn detect_pe(data: &[u8], cap: u64) -> (u64, &'static str) {
    if data.len() < 64 {
        return (cap.min(data.len() as u64), "unknown");
    }
    let pe_offset = u32::from_le_bytes([data[0x3C], data[0x3D], data[0x3E], data[0x3F]]) as usize;
    if pe_offset + 0x54 <= data.len() {
        let size_of_image = u32::from_le_bytes([
            data[pe_offset + 0x50],
            data[pe_offset + 0x51],
            data[pe_offset + 0x52],
            data[pe_offset + 0x53],
        ]) as u64;
        if size_of_image > 512 && size_of_image <= cap {
            return (size_of_image, "carved");
        }
    }
    (cap.min(512 * 1024), "unknown")
}
