use crate::attributes::{best_file_name, AttributeValue};
use crate::boot::BootSector;
use crate::mft::{parse_mft_entry, MftEntry};
use crate::mft_record::{
    derive_mft_index, fixup_mft_record, record_flags, sequence_from_record, synthetic_mft_index,
    validate_record_structure, FLAG_IN_USE,
};
use crate::{NtfsError, Result};
use baize_io::{open_read_only, BlockDevice, RegionKind, ScanProgress};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;

const SYSTEM_ENTRY_MAX: u64 = 11;

pub const DEFAULT_BATCH_BYTES: u64 = 1 << 20;
pub const MAX_CARVE_WORKERS: usize = 64;

/// Layer 2 MFT carve tuning (parallel workers and batch read size).
#[derive(Debug, Clone, Copy)]
pub struct CarveOptions {
    pub workers: usize,
    pub batch_bytes: u64,
}

impl Default for CarveOptions {
    fn default() -> Self {
        Self {
            workers: 1,
            batch_bytes: DEFAULT_BATCH_BYTES,
        }
    }
}

impl CarveOptions {
    pub fn normalized(self) -> Self {
        let workers = if self.workers == 0 {
            1
        } else {
            self.workers.min(MAX_CARVE_WORKERS)
        };
        Self {
            workers,
            batch_bytes: self.batch_bytes.max(1),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CarvedRecord {
    pub disk_offset: u64,
    pub record_size: usize,
    pub mft_index: u64,
    pub sequence: u16,
    pub entry: MftEntry,
    pub raw: Vec<u8>,
}

fn align_up(value: u64, align: u64) -> u64 {
    if align == 0 {
        return value;
    }
    ((value + align - 1) / align) * align
}

fn align_down(value: u64, align: u64) -> u64 {
    if align == 0 {
        return value;
    }
    (value / align) * align
}

/// Split `[0, total_bytes)` into worker ranges aligned to `record_size`.
pub fn split_aligned_ranges(total_bytes: u64, record_size: usize, workers: usize) -> Vec<(u64, u64)> {
    let rs = record_size as u64;
    if record_size == 0 {
        return Vec::new();
    }

    let aligned_total = align_down(total_bytes, rs);
    if aligned_total == 0 {
        return Vec::new();
    }

    if workers <= 1 {
        return vec![(0, aligned_total)];
    }

    let workers = workers.min(MAX_CARVE_WORKERS);
    let slots = aligned_total / rs;
    if slots == 0 {
        return Vec::new();
    }

    let base_slots = slots / workers as u64;
    let remainder = slots % workers as u64;

    let mut ranges = Vec::with_capacity(workers);
    let mut start = 0u64;
    for i in 0..workers {
        let extra = if (i as u64) < remainder { 1 } else { 0 };
        let count = base_slots + extra;
        if count == 0 {
            continue;
        }
        let end = start + count * rs;
        ranges.push((start, end));
        start = end;
    }
    ranges
}

fn try_parse_carved_slot(
    buf: &mut [u8],
    offset: u64,
    record_size: usize,
    sector_size: usize,
    mft_base: u64,
) -> Option<CarvedRecord> {
    fixup_mft_record(buf, sector_size);
    if !validate_record_structure(buf) {
        return None;
    }

    let mft_index = derive_mft_index(buf, offset, mft_base, record_size)
        .unwrap_or_else(|| synthetic_mft_index(offset, record_size));
    let sequence = sequence_from_record(buf);
    let entry = parse_mft_entry(mft_index, buf).ok()?;
    if !should_keep_carved(mft_index, &entry) {
        return None;
    }

    Some(CarvedRecord {
        disk_offset: offset,
        record_size,
        mft_index,
        sequence,
        entry,
        raw: buf.to_vec(),
    })
}

/// Mark boot sector and $MFT regions on a scan progress map.
pub fn mark_ntfs_system_regions(progress: &dyn ScanProgress, boot: &BootSector, image_len: u64) {
    let bpc = boot.bytes_per_cluster();
    progress.on_region(0, 512.min(image_len), RegionKind::System);
    let mft_off = boot.mft_byte_offset();
    let mft_span = (64u64).saturating_mul(bpc).min(image_len.saturating_sub(mft_off));
    if mft_span > 0 {
        progress.on_region(mft_off, mft_off + mft_span, RegionKind::System);
    }
    let mirror_off = boot.mft_mirror_cluster.saturating_mul(bpc);
    let mirror_span = (16u64).saturating_mul(bpc).min(image_len.saturating_sub(mirror_off));
    if mirror_span > 0 {
        progress.on_region(mirror_off, mirror_off + mirror_span, RegionKind::System);
    }
}

/// Scan a byte range for MFT records using batched sequential reads.
pub fn carve_mft_records_range<D: BlockDevice>(
    device: &mut D,
    start: u64,
    end: u64,
    record_size: usize,
    sector_size: usize,
    mft_base: u64,
    batch_bytes: u64,
    progress: Option<&dyn ScanProgress>,
    worker: Option<(usize, usize)>,
) -> Result<Vec<CarvedRecord>> {
    let rs = record_size as u64;
    if record_size == 0 || end <= start {
        return Ok(Vec::new());
    }

    let batch_bytes = batch_bytes.max(rs).max(1);
    let range_len = end.saturating_sub(start);
    let image_len = device.total_sectors() * device.sector_size();
    let mut found = Vec::new();
    let mut offset = align_up(start, rs);

    while offset + rs <= end {
        let remaining = end - offset;
        let batch_len = align_down(remaining.min(batch_bytes), rs);
        if batch_len < rs {
            let mut buf = vec![0u8; record_size];
            if device.read_bytes(offset, &mut buf).is_ok() {
                if let Some(record) =
                    try_parse_carved_slot(&mut buf, offset, record_size, sector_size, mft_base)
                {
                    report_index_hit(progress, record.disk_offset, rs);
                    found.push(record);
                }
            }
            report_range_scanned(
                progress,
                worker,
                start,
                range_len,
                offset + rs - start,
                image_len,
            );
            offset += rs;
            continue;
        }

        let mut batch_buf = vec![0u8; batch_len as usize];
        if device.read_bytes(offset, &mut batch_buf).is_err() {
            offset += rs;
            continue;
        }

        for slot in (0..batch_len).step_by(record_size) {
            let slot_offset = offset + slot;
            let start_idx = slot as usize;
            let end_idx = start_idx + record_size;
            let mut slot_buf = batch_buf[start_idx..end_idx].to_vec();
            if let Some(record) = try_parse_carved_slot(
                &mut slot_buf,
                slot_offset,
                record_size,
                sector_size,
                mft_base,
            ) {
                report_index_hit(progress, record.disk_offset, rs);
                found.push(record);
            }
        }

        offset += batch_len;
        report_range_scanned(progress, worker, start, range_len, offset - start, image_len);
    }

    Ok(found)
}

fn report_index_hit(progress: Option<&dyn ScanProgress>, offset: u64, record_size: u64) {
    if let Some(p) = progress {
        p.on_region(offset, offset + record_size, RegionKind::Indexed);
    }
}

fn report_range_scanned(
    progress: Option<&dyn ScanProgress>,
    worker: Option<(usize, usize)>,
    range_start: u64,
    range_len: u64,
    scanned_in_range: u64,
    total_bytes: u64,
) {
    let Some(p) = progress else {
        return;
    };
    let end = range_start + scanned_in_range.min(range_len);
    if end > range_start {
        p.on_region(range_start, end, RegionKind::Scanned);
    }
    if let Some((workers, worker_id)) = worker {
        p.on_worker_bytes(workers, worker_id, scanned_in_range.min(range_len), range_len);
    } else {
        p.on_bytes(end.min(total_bytes), total_bytes);
    }
}

/// Scan the entire device for MFT records at a given record size (single handle).
pub fn carve_mft_records<D: BlockDevice>(
    device: &mut D,
    record_size: usize,
    sector_size: usize,
    mft_base: u64,
) -> Result<Vec<CarvedRecord>> {
    carve_mft_records_with_batch(device, record_size, sector_size, mft_base, DEFAULT_BATCH_BYTES, None)
}

pub fn carve_mft_records_with_batch<D: BlockDevice>(
    device: &mut D,
    record_size: usize,
    sector_size: usize,
    mft_base: u64,
    batch_bytes: u64,
    progress: Option<&dyn ScanProgress>,
) -> Result<Vec<CarvedRecord>> {
    let image_len = device.total_sectors() * device.sector_size();
    if record_size == 0 || image_len < record_size as u64 {
        return Ok(Vec::new());
    }

    carve_mft_records_range(
        device,
        0,
        image_len,
        record_size,
        sector_size,
        mft_base,
        batch_bytes,
        progress,
        None,
    )
}

/// Parallel MFT carve using one read-only handle per worker.
pub fn carve_mft_records_parallel(
    source: &Path,
    record_size: usize,
    sector_size: usize,
    mft_base: u64,
    image_len: u64,
    opts: CarveOptions,
    progress: Option<&dyn ScanProgress>,
) -> Result<Vec<CarvedRecord>> {
    let opts = opts.normalized();
    if opts.workers <= 1 {
        let mut device = open_read_only(source).map_err(NtfsError::Io)?;
        return carve_mft_records_with_batch(
            &mut device,
            record_size,
            sector_size,
            mft_base,
            opts.batch_bytes,
            progress,
        );
    }

    let ranges = split_aligned_ranges(image_len, record_size, opts.workers);
    let workers = ranges.len();
    let results: Result<Vec<Vec<CarvedRecord>>> = ranges
        .into_par_iter()
        .enumerate()
        .map(|(worker_id, (start, end))| {
            let mut device = open_read_only(source).map_err(NtfsError::Io)?;
            carve_mft_records_range(
                &mut device,
                start,
                end,
                record_size,
                sector_size,
                mft_base,
                opts.batch_bytes,
                progress,
                Some((workers, worker_id)),
            )
        })
        .collect();

    Ok(results?.into_iter().flatten().collect())
}

/// Run one or two record-size passes and apply the post-carve pipeline.
pub fn carve_all_passes(
    source: &Path,
    device: &mut baize_io::ReadOnlyDevice,
    boot: &BootSector,
    opts: CarveOptions,
    progress: Option<&dyn ScanProgress>,
) -> Result<Vec<CarvedRecord>> {
    let opts = opts.normalized();
    let sector_size = boot.bytes_per_sector as usize;
    let record_size = boot.mft_record_size() as usize;
    let mft_base = boot.mft_byte_offset();
    let image_len = device.total_sectors() * device.sector_size();

    if let Some(p) = progress {
        p.on_bytes(0, image_len);
        mark_ntfs_system_regions(p, boot, image_len);
    }

    let passes: Vec<usize> = if record_size == 4096 {
        vec![4096]
    } else {
        vec![record_size, 4096]
    };

    let mut records = Vec::new();
    if opts.workers <= 1 {
        for pass_rs in passes {
            records.extend(carve_mft_records_with_batch(
                device,
                pass_rs,
                sector_size,
                mft_base,
                opts.batch_bytes,
                progress,
            )?);
        }
    } else {
        let pass_results: Result<Vec<Vec<CarvedRecord>>> = passes
            .into_par_iter()
            .map(|pass_rs| {
                carve_mft_records_parallel(
                    source,
                    pass_rs,
                    sector_size,
                    mft_base,
                    image_len,
                    opts,
                    progress,
                )
            })
            .collect();
        for pass_records in pass_results? {
            records.extend(pass_records);
        }
    }

    if let Some(p) = progress {
        p.on_bytes(image_len, image_len);
    }

    let records = dedupe_by_offset(records);
    let records = dedupe_prefer_old_fragments(boot, records);
    let records = drop_synthetic_fragments(records, record_size);
    Ok(filter_new_fs_active(boot, records))
}

fn is_at_new_mft_slot(record: &CarvedRecord, boot: &BootSector) -> bool {
    let record_size = boot.mft_record_size() as usize;
    if record.record_size != record_size {
        return false;
    }
    let expected = boot.mft_byte_offset() + record.mft_index * record_size as u64;
    record.disk_offset == expected
}

/// Remove exact duplicate offsets (from multi-size scans).
pub fn dedupe_by_offset(records: Vec<CarvedRecord>) -> Vec<CarvedRecord> {
    let mut map: HashMap<u64, CarvedRecord> = HashMap::new();
    for record in records {
        map.entry(record.disk_offset).or_insert(record);
    }
    let mut out: Vec<_> = map.into_values().collect();
    out.sort_by_key(|r| r.disk_offset);
    out
}

/// Prefer pre-format fragments over new-FS slots when deduplicating by MFT index.
pub fn dedupe_prefer_old_fragments(
    boot: &BootSector,
    records: Vec<CarvedRecord>,
) -> Vec<CarvedRecord> {
    let mut best: HashMap<u64, CarvedRecord> = HashMap::new();

    for record in records {
        best.entry(record.mft_index)
            .and_modify(|existing| {
                if is_better_carved_with_boot(&record, existing, boot) {
                    *existing = record.clone();
                }
            })
            .or_insert(record);
    }

    let mut out: Vec<_> = best.into_values().collect();
    out.sort_by_key(|r| r.mft_index);
    out
}

fn is_better_carved_with_boot(a: &CarvedRecord, b: &CarvedRecord, boot: &BootSector) -> bool {
    let a_data = a.entry.data_attribute.is_some();
    let b_data = b.entry.data_attribute.is_some();
    if a_data != b_data {
        return a_data;
    }
    let a_new = is_at_new_mft_slot(a, boot);
    let b_new = is_at_new_mft_slot(b, boot);
    if a_new != b_new {
        return !a_new;
    }
    is_better_carved(a, b)
}

fn should_keep_carved(mft_index: u64, entry: &MftEntry) -> bool {
    let name = best_file_name(&entry.file_names);

    if entry.is_directory {
        return name.is_some();
    }

    let Some(name) = name else {
        return false;
    };

    if name.name.starts_with('$') {
        return false;
    }

    if entry.data_attribute.is_none() {
        return false;
    }

    if mft_index <= SYSTEM_ENTRY_MAX {
        return false;
    }

    entry.standard_info.is_some()
}

/// Drop off-MFT fragments addressed with synthetic indices (common false positives).
pub fn drop_synthetic_fragments(
    records: Vec<CarvedRecord>,
    record_size: usize,
) -> Vec<CarvedRecord> {
    let synthetic_min = synthetic_mft_index(0, record_size);
    records
        .into_iter()
        .filter(|r| r.mft_index < synthetic_min)
        .collect()
}

fn is_better_carved(a: &CarvedRecord, b: &CarvedRecord) -> bool {
    if a.sequence != b.sequence {
        return a.sequence > b.sequence;
    }
    a.disk_offset < b.disk_offset
}

/// Remove carved records that match active **system** slots in the new sequential MFT.
///
/// Pre-format user files often remain in-use at their old MFT slots after a
/// quick format that only rewrites the boot sector; those must be kept.
pub fn filter_new_fs_active(boot: &BootSector, records: Vec<CarvedRecord>) -> Vec<CarvedRecord> {
    let record_size = boot.mft_record_size() as usize;
    let mft_base = boot.mft_byte_offset();

    records
        .into_iter()
        .filter(|r| {
            if r.mft_index >= synthetic_mft_index(0, record_size) {
                return true;
            }
            if r.record_size != record_size {
                return true;
            }
            let expected = mft_base + r.mft_index * record_size as u64;
            if r.disk_offset != expected {
                return true;
            }
            if r.mft_index > SYSTEM_ENTRY_MAX {
                return true;
            }
            // System/meta entries: drop active new-FS placeholders, keep deleted remnants.
            r.entry.is_deleted || record_flags(&r.raw) & FLAG_IN_USE == 0
        })
        .collect()
}

pub fn read_attribute_data<D: BlockDevice>(
    device: &mut D,
    boot: &BootSector,
    attr: &AttributeValue,
) -> Result<Vec<u8>> {
    if attr.resident {
        return Ok(attr.data.clone());
    }

    let bpc = boot.bytes_per_cluster();
    let mut out = Vec::with_capacity(attr.data_size as usize);
    for run in &attr.runs {
        let byte_len = run.cluster_count * bpc;
        let offset = run.lcn * bpc;
        let mut buf = vec![0u8; byte_len as usize];
        device.read_bytes(offset, &mut buf).map_err(NtfsError::Io)?;
        out.extend_from_slice(&buf);
    }
    if out.len() > attr.data_size as usize {
        out.truncate(attr.data_size as usize);
    }
    Ok(out)
}

#[cfg(test)]
mod carve_fixture_tests {
    use super::*;
    use crate::boot::BootSector;
    use baize_io::ImageReader;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn split_aligned_ranges_covers_full_image_without_gaps() {
        let total = 4096 * 100 + 512;
        let ranges = split_aligned_ranges(total, 4096, 4);
        assert_eq!(ranges.first().map(|r| r.0), Some(0));
        assert_eq!(ranges.last().map(|r| r.1), Some(4096 * 100));
        for window in ranges.windows(2) {
            assert_eq!(window[0].1, window[1].0);
        }
        for (start, end) in &ranges {
            assert_eq!(*start % 4096, 0);
            assert_eq!(*end % 4096, 0);
            assert!(end > start);
        }
    }

    #[test]
    fn parallel_carve_matches_single_thread_on_fixture() {
        let path = fixture("ntfs-deleted-v1.img");
        if !path.exists() {
            return;
        }

        let mut device = ImageReader::open(&path).unwrap();
        let mut boot_buf = vec![0u8; 512];
        device.read_sector(0, &mut boot_buf).unwrap();
        let boot = BootSector::parse(&boot_buf).unwrap();
        let rs = boot.mft_record_size() as usize;
        let base = boot.mft_byte_offset();
        let image_len = device.total_sectors() * device.sector_size();

        let single = carve_mft_records(&mut device, rs, boot.bytes_per_sector as usize, base).unwrap();
        let parallel = carve_mft_records_parallel(
            &path,
            rs,
            boot.bytes_per_sector as usize,
            base,
            image_len,
            CarveOptions {
                workers: 4,
                batch_bytes: DEFAULT_BATCH_BYTES,
            },
            None,
        )
        .unwrap();

        let mut single_offsets: Vec<_> = single.iter().map(|r| r.disk_offset).collect();
        let mut parallel_offsets: Vec<_> = parallel.iter().map(|r| r.disk_offset).collect();
        single_offsets.sort_unstable();
        parallel_offsets.sort_unstable();
        assert_eq!(single_offsets, parallel_offsets);
    }

    #[test]
    fn carve_pipeline_counts_on_deleted_fixture() {
        let path = fixture("ntfs-deleted-v1.img");
        if !path.exists() {
            return;
        }
        let mut device = ImageReader::open(&path).unwrap();
        let mut boot_buf = vec![0u8; 512];
        device.read_sector(0, &mut boot_buf).unwrap();
        let boot = BootSector::parse(&boot_buf).unwrap();
        let rs = boot.mft_record_size() as usize;
        let base = boot.mft_byte_offset();

        for idx in [67u64, 68, 70] {
            let off = base + idx * rs as u64;
            let mut buf = vec![0u8; rs];
            device.read_bytes(off, &mut buf).unwrap();
            fixup_mft_record(&mut buf, boot.bytes_per_sector as usize);
            let valid = validate_record_structure(&buf);
            let mft_idx = derive_mft_index(&buf, off, base, rs);
            let parsed = mft_idx.and_then(|i| parse_mft_entry(i, &buf).ok());
            let keep = parsed
                .as_ref()
                .map(|e| should_keep_carved(idx, e))
                .unwrap_or(false);
            eprintln!(
                "idx={idx} valid={valid} mft_from_record={mft_idx:?} parsed={} keep={keep} deleted={:?} has_data={}",
                parsed.is_some(),
                parsed.as_ref().map(|e| e.is_deleted),
                parsed.as_ref().and_then(|e| e.data_attribute.as_ref()).is_some()
            );
        }

        let raw = carve_mft_records(&mut device, rs, boot.bytes_per_sector as usize, base).unwrap();
        eprintln!("raw carve count={}", raw.len());
        let indices: Vec<_> = raw.iter().map(|r| r.mft_index).collect();
        eprintln!(
            "raw indices contain 67={} 68={} 70={}",
            indices.contains(&67),
            indices.contains(&68),
            indices.contains(&70)
        );

        let deduped = dedupe_prefer_old_fragments(&boot, dedupe_by_offset(raw));
        eprintln!("after dedupe count={}", deduped.len());
        let filtered = filter_new_fs_active(&boot, deduped);
        eprintln!("after filter count={}", filtered.len());
        for r in &filtered {
            if [67, 68, 70].contains(&r.mft_index) {
                eprintln!(
                    "  kept mft={} off={} deleted={}",
                    r.mft_index, r.disk_offset, r.entry.is_deleted
                );
            }
        }
    }

    #[test]
    fn carve_pipeline_counts_on_quickformat_fixture() {
        let path = fixture("ntfs-quickformat-v1.img");
        if !path.exists() {
            return;
        }
        let mut device = ImageReader::open(&path).unwrap();
        let mut boot_buf = vec![0u8; 512];
        device.read_sector(0, &mut boot_buf).unwrap();
        let boot = BootSector::parse(&boot_buf).unwrap();
        let rs = boot.mft_record_size() as usize;
        let base = boot.mft_byte_offset();
        eprintln!("quickformat boot mft_base={base} rs={rs}");

        let raw = carve_mft_records(&mut device, rs, boot.bytes_per_sector as usize, base).unwrap();
        eprintln!("raw carve count={}", raw.len());

        let deduped = dedupe_prefer_old_fragments(&boot, dedupe_by_offset(raw));
        eprintln!("after dedupe count={}", deduped.len());

        let filtered = filter_new_fs_active(&boot, deduped);
        eprintln!("after filter count={}", filtered.len());
        for r in &filtered {
            if let Some(name) = best_file_name(&r.entry.file_names) {
                eprintln!(
                    "  mft={} off={} name={} deleted={} has_data={}",
                    r.mft_index,
                    r.disk_offset,
                    name.name,
                    r.entry.is_deleted,
                    r.entry.data_attribute.is_some()
                );
            }
        }

        let volume = crate::CarvedVolume::open_carve(&path).unwrap();
        let (files, stats, _) = volume.scan_files().unwrap();
        eprintln!(
            "volume files={} high={} partial={} flat={}",
            files.len(),
            stats.high,
            stats.partial,
            stats.flat
        );
    }

    #[test]
    fn dedupe_keeps_higher_sequence() {
        let boot = BootSector {
            bytes_per_sector: 512,
            sectors_per_cluster: 8,
            total_sectors: 204800,
            mft_cluster: 4,
            mft_mirror_cluster: 5,
            clusters_per_mft_record: -10,
            clusters_per_index_record: -4,
        };
        let mk = |idx, seq, off| CarvedRecord {
            disk_offset: off,
            record_size: 1024,
            mft_index: idx,
            sequence: seq,
            entry: MftEntry {
                index: idx,
                is_deleted: false,
                is_directory: false,
                file_names: vec![],
                standard_info: None,
                data_attribute: Some(AttributeValue {
                    name: None,
                    resident: true,
                    data: vec![1],
                    data_size: 1,
                    runs: vec![],
                }),
            },
            raw: vec![0; 1024],
        };
        let records = vec![mk(42, 1, 1000), mk(42, 5, 2000)];
        let deduped = dedupe_prefer_old_fragments(&boot, records);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].sequence, 5);
    }
}
