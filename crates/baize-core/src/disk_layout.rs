use crate::file_kind::{self, classify_cell_kind};
use crate::types::{DeletedFileInfo, ScanResult};
use baize_io::{open_read_only, BlockDevice};
use baize_ntfs::BootSector;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Horizontal strip segments (defrag-style disk map).
pub const DISK_STRIP_CELLS: usize = 512;

/// Cell kind IDs for the disk layout strip.
pub const CELL_FREE: u8 = 0;
pub const CELL_SYSTEM: u8 = 1;
pub const CELL_INDEX: u8 = 2;
pub const CELL_FILE_IMAGE: u8 = 3;
pub const CELL_FILE_DOCUMENT: u8 = 4;
pub const CELL_FILE_VIDEO: u8 = 5;
pub const CELL_FILE_AUDIO: u8 = 6;
pub const CELL_FILE_ARCHIVE: u8 = 7;
pub const CELL_FILE_TEXT: u8 = 8;
pub const CELL_FILE_PDF: u8 = 9;
pub const CELL_FILE_OTHER: u8 = 10;
pub const CELL_FILE_CODE: u8 = file_kind::CELL_FILE_CODE;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskLayoutHints {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mft_byte_offset: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mft_record_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskLayoutLegendItem {
    pub kind: u8,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskLayoutSnapshot {
    pub total_bytes: u64,
    pub cells: Vec<u8>,
    pub legend: Vec<DiskLayoutLegendItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskLayoutProgressSnapshot {
    pub layout: DiskLayoutSnapshot,
    pub files_processed: usize,
    pub files_total: usize,
}

pub struct DiskLayoutBuilder {
    total_bytes: u64,
    cells: Vec<u8>,
    hints: DiskLayoutHints,
    layer: u8,
    record_size: u64,
}

impl DiskLayoutBuilder {
    pub fn new(total_bytes: u64, hints: &DiskLayoutHints, layer: u8) -> Self {
        let total_bytes = total_bytes.max(1);
        let mut cells = vec![CELL_FREE; DISK_STRIP_CELLS];
        paint_region(&mut cells, total_bytes, 0, 512.min(total_bytes), CELL_SYSTEM);
        if let Some(mft_off) = hints.mft_byte_offset {
            let record_size = hints.mft_record_size.unwrap_or(1024);
            let mft_span = record_size.saturating_mul(64);
            let end = mft_off.saturating_add(mft_span).min(total_bytes);
            if end > mft_off {
                paint_region(&mut cells, total_bytes, mft_off, end, CELL_SYSTEM);
            }
        }
        Self {
            total_bytes,
            cells,
            hints: hints.clone(),
            layer,
            record_size: hints.mft_record_size.unwrap_or(1024),
        }
    }

    pub fn paint_files_batch(&mut self, files: &[DeletedFileInfo]) {
        for file in files {
            match self.layer {
                2 | 3 => paint_file_blob(&mut self.cells, self.total_bytes, file),
                _ => {
                    if file.disk_offset.is_some() {
                        paint_file_blob(&mut self.cells, self.total_bytes, file);
                    } else if let Some(mft_off) = self.hints.mft_byte_offset {
                        let off =
                            mft_off.saturating_add(file.mft_index.saturating_mul(self.record_size));
                        paint_region(
                            &mut self.cells,
                            self.total_bytes,
                            off,
                            off.saturating_add(self.record_size).min(self.total_bytes),
                            CELL_INDEX,
                        );
                    }
                }
            }
        }
    }

    pub fn snapshot_partial(&self, files_processed: usize, files_total: usize) -> DiskLayoutProgressSnapshot {
        DiskLayoutProgressSnapshot {
            layout: self.snapshot_layout(),
            files_processed,
            files_total,
        }
    }

    pub fn finish(self) -> DiskLayoutSnapshot {
        self.snapshot_layout()
    }

    fn snapshot_layout(&self) -> DiskLayoutSnapshot {
        DiskLayoutSnapshot {
            total_bytes: self.total_bytes,
            cells: self.cells.clone(),
            legend: build_legend(&self.cells),
        }
    }
}

/// Bootstrap layout: system + MFT only (scan complete placeholder).
pub fn bootstrap_disk_layout(total_bytes: u64, hints: &DiskLayoutHints) -> DiskLayoutSnapshot {
    DiskLayoutBuilder::new(total_bytes, hints, 1).finish()
}

pub fn disk_layout_hints_from_image(path: impl AsRef<Path>) -> DiskLayoutHints {
    let path = path.as_ref();
    let Ok(mut device) = open_read_only(path) else {
        return DiskLayoutHints::default();
    };
    let mut buf = [0u8; 512];
    if device.read_sector(0, &mut buf).is_err() {
        return DiskLayoutHints::default();
    }
    let Ok(boot) = BootSector::parse(&buf) else {
        return DiskLayoutHints::default();
    };
    DiskLayoutHints {
        mft_byte_offset: Some(boot.mft_byte_offset()),
        mft_record_size: Some(boot.mft_record_size()),
    }
}

pub fn build_disk_layout(
    scan: &ScanResult,
    total_bytes: u64,
    hints: &DiskLayoutHints,
) -> DiskLayoutSnapshot {
    let mut builder = DiskLayoutBuilder::new(total_bytes, hints, scan.layer);
    builder.paint_files_batch(&scan.files);
    builder.finish()
}

fn paint_file_blob(cells: &mut [u8], total_bytes: u64, file: &DeletedFileInfo) {
    let Some(off) = file.disk_offset else {
        return;
    };
    let min_span = 512u64;
    let span = file.size.max(min_span);
    let end = off.saturating_add(span).min(total_bytes);
    if end <= off {
        return;
    }
    paint_region(cells, total_bytes, off, end, classify_cell_kind(file));
}

fn cell_priority(kind: u8) -> u8 {
    match kind {
        CELL_FREE => 0,
        CELL_INDEX => 3,
        CELL_SYSTEM => 4,
        CELL_FILE_OTHER | CELL_FILE_IMAGE | CELL_FILE_DOCUMENT | CELL_FILE_VIDEO
        | CELL_FILE_AUDIO | CELL_FILE_ARCHIVE | CELL_FILE_TEXT | CELL_FILE_PDF
        | CELL_FILE_CODE => 5,
        _ => 1,
    }
}

fn merge_cell(current: u8, next: u8) -> u8 {
    if cell_priority(next) >= cell_priority(current) {
        next
    } else {
        current
    }
}

fn paint_region(cells: &mut [u8], total_bytes: u64, start: u64, end: u64, kind: u8) {
    if end <= start || kind == CELL_FREE {
        return;
    }
    let n = cells.len();
    if n == 0 {
        return;
    }
    let start_cell = ((start as u128 * n as u128) / total_bytes as u128) as usize;
    let end_cell = ((end.saturating_sub(1) as u128 * n as u128) / total_bytes as u128) as usize;
    let start_cell = start_cell.min(n - 1);
    let mut end_cell = end_cell.min(n - 1);
    const MIN_SPAN_CELLS: usize = 2;
    if end_cell.saturating_sub(start_cell) + 1 < MIN_SPAN_CELLS {
        end_cell = (start_cell + MIN_SPAN_CELLS - 1).min(n - 1);
    }
    for idx in start_cell..=end_cell {
        cells[idx] = merge_cell(cells[idx], kind);
    }
}

fn build_legend(cells: &[u8]) -> Vec<DiskLayoutLegendItem> {
    let mut used = [false; 24];
    for &kind in cells {
        if (kind as usize) < used.len() {
            used[kind as usize] = true;
        }
    }

    let mut legend = Vec::new();
    let mut push = |kind: u8, label: &str| {
        if used.get(kind as usize).copied().unwrap_or(false) {
            legend.push(DiskLayoutLegendItem {
                kind,
                label: label.into(),
            });
        }
    };

    push(CELL_FREE, "空白");
    push(CELL_SYSTEM, "系统区");
    push(CELL_INDEX, "索引/MFT");
    push(CELL_FILE_IMAGE, "图片");
    push(CELL_FILE_DOCUMENT, "文档");
    push(CELL_FILE_VIDEO, "视频");
    push(CELL_FILE_AUDIO, "音频");
    push(CELL_FILE_ARCHIVE, "压缩包");
    push(CELL_FILE_TEXT, "文本");
    push(CELL_FILE_PDF, "PDF");
    push(CELL_FILE_CODE, "代码/配置");
    push(CELL_FILE_OTHER, "其他文件");

    legend
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::DeletedFileInfo;

    fn file(off: u64, size: u64, name: &str, file_type: Option<&str>) -> DeletedFileInfo {
        DeletedFileInfo {
            mft_index: off / 1024,
            disk_offset: Some(off),
            path: format!("\\carved\\{name}"),
            file_name: name.into(),
            size,
            recoverable: true,
            reason: None,
            modified: None,
            path_confidence: None,
            output_layout: None,
            flat_reason: None,
            integrity: None,
            carve_id: Some(off),
            file_type: file_type.map(str::to_string),
            corrected_file_type: None,
            corrected_extension: None,
            quality_score: None,
            quality_reason: None,
            source: None,
            llm_summary: None,
            llm_renamed: None,
            llm_suggested_path: None,
            llm_path_confidence: None,
            llm_path_reason: None,
        }
    }

    #[test]
    fn layer2_paints_carved_files_by_type() {
        let scan = ScanResult {
            image: "x.img".into(),
            layer: 2,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: 1,
            recoverable_count: 1,
            triage_summary: None,
            disk_layout: None,
            files: vec![file(1_000_000, 8192, "a.pdf", Some("pdf"))],
        };
        let layout = build_disk_layout(&scan, 16_000_000, &DiskLayoutHints::default());
        assert!(layout.cells.iter().any(|&c| c == CELL_FILE_PDF));
        assert!(layout.legend.iter().any(|l| l.label == "PDF"));
    }

    #[test]
    fn layer3_paints_file_regions_by_type() {
        let scan = ScanResult {
            image: "x.img".into(),
            layer: 3,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: 2,
            recoverable_count: 2,
            triage_summary: None,
            disk_layout: None,
            files: vec![
                file(0, 4096, "a.jpg", Some("jpeg")),
                file(8192, 4096, "b.pdf", Some("pdf")),
            ],
        };
        let layout = build_disk_layout(&scan, 16_384, &DiskLayoutHints::default());
        assert!(layout.cells.iter().any(|&c| c == CELL_FILE_IMAGE));
        assert!(layout.cells.iter().any(|&c| c == CELL_FILE_PDF));
        assert!(layout.legend.iter().any(|l| l.label == "图片"));
    }

    #[test]
    fn system_region_painted_at_boot_and_mft() {
        let scan = ScanResult {
            image: "x.img".into(),
            layer: 1,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: 0,
            recoverable_count: 0,
            triage_summary: None,
            disk_layout: None,
            files: vec![],
        };
        let hints = DiskLayoutHints {
            mft_byte_offset: Some(4096),
            mft_record_size: Some(1024),
        };
        let layout = build_disk_layout(&scan, 65_536, &hints);
        assert_eq!(layout.cells[0], CELL_SYSTEM);
        assert!(layout.cells.contains(&CELL_SYSTEM));
    }

    #[test]
    fn builder_batches_match_single_pass() {
        let files: Vec<_> = (0..20)
            .map(|i| {
                let name = if i % 2 == 0 { "a.pdf" } else { "main.cpp" };
                file(i as u64 * 50_000, 8192, name, None)
            })
            .collect();
        let scan = ScanResult {
            image: "x.img".into(),
            layer: 2,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: files.len(),
            recoverable_count: files.len(),
            triage_summary: None,
            disk_layout: None,
            files: files.clone(),
        };
        let hints = DiskLayoutHints::default();
        let one_shot = build_disk_layout(&scan, 16_000_000, &hints);

        let mut builder = DiskLayoutBuilder::new(16_000_000, &hints, 2);
        for chunk in files.chunks(7) {
            builder.paint_files_batch(chunk);
        }
        let batched = builder.finish();

        assert_eq!(one_shot.cells, batched.cells);
    }

    #[test]
    fn cpp_painted_as_code() {
        let scan = ScanResult {
            image: "x.img".into(),
            layer: 2,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: 1,
            recoverable_count: 1,
            triage_summary: None,
            disk_layout: None,
            files: vec![file(2_000_000, 8192, "main.cpp", None)],
        };
        let layout = build_disk_layout(&scan, 16_000_000, &DiskLayoutHints::default());
        assert!(layout.cells.iter().any(|&c| c == CELL_FILE_CODE));
    }
}
