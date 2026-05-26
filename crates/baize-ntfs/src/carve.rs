use crate::attributes::{best_file_name, AttributeValue};
use crate::boot::BootSector;
use crate::mft::{parse_mft_entry, MftEntry};
use crate::mft_record::{
    derive_mft_index, fixup_mft_record, record_flags, sequence_from_record, synthetic_mft_index,
    validate_record_structure, FLAG_IN_USE,
};
use crate::{NtfsError, Result};
use baize_io::BlockDevice;
use std::collections::HashMap;

const SYSTEM_ENTRY_MAX: u64 = 11;

#[derive(Debug, Clone)]
pub struct CarvedRecord {
    pub disk_offset: u64,
    pub record_size: usize,
    pub mft_index: u64,
    pub sequence: u16,
    pub entry: MftEntry,
    pub raw: Vec<u8>,
}

/// Scan the entire device for MFT records at a given record size.
pub fn carve_mft_records<D: BlockDevice>(
    device: &mut D,
    record_size: usize,
    sector_size: usize,
    mft_base: u64,
) -> Result<Vec<CarvedRecord>> {
    let image_len = device.total_sectors() * device.sector_size();
    if record_size == 0 || image_len < record_size as u64 {
        return Ok(Vec::new());
    }

    let mut found = Vec::new();
    let mut offset = 0u64;

    while offset + record_size as u64 <= image_len {
        let mut buf = vec![0u8; record_size];
        if device.read_bytes(offset, &mut buf).is_err() {
            offset += record_size as u64;
            continue;
        }

        fixup_mft_record(&mut buf, sector_size);

        if validate_record_structure(&buf) {
            let mft_index = derive_mft_index(&buf, offset, mft_base, record_size)
                .unwrap_or_else(|| synthetic_mft_index(offset, record_size));
            let sequence = sequence_from_record(&buf);
            if let Ok(entry) = parse_mft_entry(mft_index, &buf) {
                if should_keep_carved(mft_index, &entry) {
                    found.push(CarvedRecord {
                        disk_offset: offset,
                        record_size,
                        mft_index,
                        sequence,
                        entry,
                        raw: buf,
                    });
                }
            }
        }

        offset += record_size as u64;
    }

    Ok(found)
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
