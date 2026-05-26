use crate::mft::MFT_MAGIC;

/// Apply NTFS update sequence array fixup to a raw MFT record buffer.
pub fn fixup_mft_record(record: &mut [u8], sector_size: usize) {
    if record.len() < 8 || sector_size < 2 {
        return;
    }
    let usa_offset = u16::from_le_bytes([record[4], record[5]]) as usize;
    let usa_count = u16::from_le_bytes([record[6], record[7]]) as usize;
    if usa_count < 2 || usa_offset + usa_count * 2 > record.len() {
        return;
    }
    for i in 1..usa_count {
        let sector_end = i * sector_size - 2;
        if sector_end + 2 > record.len() {
            break;
        }
        let usa_pos = usa_offset + i * 2;
        if usa_pos + 2 > record.len() {
            break;
        }
        record[sector_end] = record[usa_pos];
        record[sector_end + 1] = record[usa_pos + 1];
    }
}

pub fn mft_index_from_record(record: &[u8]) -> Option<u64> {
    if record.len() < 0x28 {
        return None;
    }
    let magic = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
    if magic != MFT_MAGIC {
        return None;
    }
    let reference = u64::from_le_bytes(record[0x20..0x28].try_into().ok()?);
    Some(reference & 0x0000_FFFF_FFFF_FFFF)
}

/// Derive logical MFT index for a carved record.
///
/// Deleted entries often clear the base file reference at offset 0x20; when the
/// record sits on an MFT slot boundary, use the positional index instead.
pub fn derive_mft_index(
    record: &[u8],
    disk_offset: u64,
    mft_base: u64,
    record_size: usize,
) -> Option<u64> {
    if let Some(idx) = mft_index_from_record(record) {
        if idx != 0 {
            return Some(idx);
        }
    }
    if record_size == 0 || disk_offset < mft_base {
        return None;
    }
    let delta = disk_offset - mft_base;
    if delta % record_size as u64 != 0 {
        return None;
    }
    Some(delta / record_size as u64)
}

/// Synthetic index for carved fragments that cannot be mapped to a logical MFT slot.
pub fn synthetic_mft_index(disk_offset: u64, record_size: usize) -> u64 {
    const SYNTHETIC_BASE: u64 = 0x0001_0000_0000_0000;
    SYNTHETIC_BASE | (disk_offset / record_size.max(1) as u64)
}

pub fn sequence_from_record(record: &[u8]) -> u16 {
    if record.len() < 0x12 {
        return 0;
    }
    u16::from_le_bytes([record[0x10], record[0x11]])
}

pub fn record_flags(record: &[u8]) -> u16 {
    if record.len() < 0x18 {
        return 0;
    }
    u16::from_le_bytes([record[0x16], record[0x17]])
}

pub const FLAG_IN_USE: u16 = 0x0001;
pub const FLAG_DIRECTORY: u16 = 0x0002;

/// Basic structural validation before full attribute parse.
pub fn validate_record_structure(record: &[u8]) -> bool {
    if record.len() < 0x20 {
        return false;
    }
    let magic = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
    if magic != MFT_MAGIC {
        return false;
    }
    let attr_offset = u16::from_le_bytes([record[0x14], record[0x15]]) as usize;
    let used_size =
        u32::from_le_bytes([record[0x18], record[0x19], record[0x1A], record[0x1B]]) as usize;
    if attr_offset < 0x30
        || attr_offset >= record.len()
        || used_size < attr_offset
        || used_size > record.len()
    {
        return false;
    }

    let mut offset = attr_offset;
    let end = used_size.min(record.len());
    let mut has_std_or_name = false;

    while offset + 4 <= end {
        let attr_type = u32::from_le_bytes([
            record[offset],
            record[offset + 1],
            record[offset + 2],
            record[offset + 3],
        ]);
        if attr_type == 0xFFFF_FFFF {
            return has_std_or_name;
        }
        let attr_len = u32::from_le_bytes([
            record[offset + 4],
            record[offset + 5],
            record[offset + 6],
            record[offset + 7],
        ]) as usize;
        if attr_len < 24 || offset + attr_len > end {
            return false;
        }
        if attr_type == 0x10 || attr_type == 0x30 {
            has_std_or_name = true;
        }
        offset += attr_len;
    }
    has_std_or_name
}

#[cfg(test)]
mod fixture_tests {
    use super::*;
    use crate::boot::BootSector;
    use baize_io::{BlockDevice, ImageReader};
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn sequential_mft_entries_validate_on_deleted_fixture() {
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

        let mut valid = 0usize;
        for idx in 0..128u64 {
            let off = base + idx * rs as u64;
            let mut buf = vec![0u8; rs];
            if device.read_bytes(off, &mut buf).is_err() {
                continue;
            }
            fixup_mft_record(&mut buf, boot.bytes_per_sector as usize);
            if validate_record_structure(&buf) {
                valid += 1;
            }
        }
        assert!(valid > 10, "expected many valid MFT entries, got {valid}");
    }
}
