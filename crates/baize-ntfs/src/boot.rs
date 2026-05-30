use crate::{NtfsError, Result};

/// Parsed NTFS boot sector (BPB).
#[derive(Debug, Clone)]
pub struct BootSector {
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub total_sectors: u64,
    pub mft_cluster: u64,
    pub mft_mirror_cluster: u64,
    pub clusters_per_mft_record: i8,
    pub clusters_per_index_record: i8,
}

impl BootSector {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() < 0x48 {
            return Err(NtfsError::InvalidBootSector);
        }
        if &data[3..7] != b"NTFS" {
            return Err(NtfsError::NotNtfsVolume);
        }

        let bytes_per_sector = u16::from_le_bytes([data[0x0B], data[0x0C]]);
        let sectors_per_cluster = data[0x0D];
        let total_sectors = u64::from_le_bytes([
            data[0x28], data[0x29], data[0x2A], data[0x2B], data[0x2C], data[0x2D], data[0x2E],
            data[0x2F],
        ]);
        let mft_cluster = u64::from_le_bytes([
            data[0x30], data[0x31], data[0x32], data[0x33], data[0x34], data[0x35], data[0x36],
            data[0x37],
        ]);
        let mft_mirror_cluster = u64::from_le_bytes([
            data[0x38], data[0x39], data[0x3A], data[0x3B], data[0x3C], data[0x3D], data[0x3E],
            data[0x3F],
        ]);
        let clusters_per_mft_record = data[0x40] as i8;
        let clusters_per_index_record = data[0x44] as i8;

        if bytes_per_sector == 0 || sectors_per_cluster == 0 {
            return Err(NtfsError::InvalidBootSector);
        }

        Ok(Self {
            bytes_per_sector,
            sectors_per_cluster,
            total_sectors,
            mft_cluster,
            mft_mirror_cluster,
            clusters_per_mft_record,
            clusters_per_index_record,
        })
    }

    pub fn bytes_per_cluster(&self) -> u64 {
        self.bytes_per_sector as u64 * self.sectors_per_cluster as u64
    }

    pub fn mft_record_size(&self) -> u64 {
        if self.clusters_per_mft_record < 0 {
            1u64 << (-self.clusters_per_mft_record as u32)
        } else {
            self.clusters_per_mft_record as u64 * self.bytes_per_cluster()
        }
    }

    pub fn mft_byte_offset(&self) -> u64 {
        self.mft_cluster * self.bytes_per_cluster()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NtfsError;

    #[test]
    fn rejects_non_ntfs_oem() {
        let mut buf = vec![0u8; 512];
        buf[3..11].copy_from_slice(b"FAT32   ");
        assert!(matches!(
            BootSector::parse(&buf),
            Err(NtfsError::NotNtfsVolume)
        ));
    }
}
