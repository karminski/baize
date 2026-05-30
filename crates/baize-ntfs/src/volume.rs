use crate::attributes::{best_file_name, AttributeValue};
use crate::boot::BootSector;
use crate::carve::read_attribute_data;
use crate::mft::{parse_mft_entry, MftEntry};
use crate::mft_record::fixup_mft_record;
use crate::{NtfsError, Result};
use baize_io::{open_read_only, BlockDevice, ReadOnlyDevice, RegionKind, ScanProgress};
use crate::carve::mark_ntfs_system_regions;

const ROOT_MFT_INDEX: u64 = 5;
const SYSTEM_ENTRY_MAX: u64 = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recoverability {
    Recoverable,
    ClusterReallocated,
    NoData,
}

#[derive(Debug, Clone)]
pub struct DeletedEntry {
    pub mft_index: u64,
    pub path: String,
    pub file_name: String,
    pub size: u64,
    pub recoverability: Recoverability,
    pub modified: Option<u64>,
}

pub struct NtfsVolume<D: BlockDevice> {
    device: D,
    boot: BootSector,
    bitmap: Vec<u8>,
    name_index: Vec<Option<(u64, String)>>,
}

impl NtfsVolume<ReadOnlyDevice> {
    pub fn open_path(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::open_path_with_progress(path, None)
    }

    pub fn open_path_with_progress(
        path: impl AsRef<std::path::Path>,
        progress: Option<&dyn ScanProgress>,
    ) -> Result<Self> {
        let device = open_read_only(path.as_ref()).map_err(NtfsError::Io)?;
        Self::open_with_progress(device, progress)
    }

    /// Alias for [`Self::open_path`] (image file or live volume).
    pub fn open_image(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::open_path(path)
    }

    pub fn open_image_with_progress(
        path: impl AsRef<std::path::Path>,
        progress: Option<&dyn ScanProgress>,
    ) -> Result<Self> {
        Self::open_path_with_progress(path, progress)
    }
}

impl<D: BlockDevice> NtfsVolume<D> {
    pub fn open(device: D) -> Result<Self> {
        Self::open_with_progress(device, None)
    }

    pub fn open_with_progress(mut device: D, progress: Option<&dyn ScanProgress>) -> Result<Self> {
        let image_len = device.total_sectors() * device.sector_size();
        let mut boot_buf = vec![0u8; 512];
        device
            .read_sector(0, &mut boot_buf)
            .map_err(NtfsError::Io)?;
        let boot = BootSector::parse(&boot_buf)?;

        if let Some(p) = progress {
            mark_ntfs_system_regions(p, &boot, image_len);
            p.on_bytes(0, image_len);
        }

        let record_size = boot.mft_record_size() as usize;
        let entry_count =
            estimate_mft_entries(&boot, image_len);
        let mft_base = boot.mft_byte_offset();
        let mft_end = mft_base.saturating_add(entry_count as u64 * record_size as u64);

        let mut name_index = vec![None; entry_count];
        for index in 0..entry_count as u64 {
            if let Ok(entry) = read_mft_entry(&mut device, &boot, index, record_size) {
                if let Some(name) = best_file_name(&entry.file_names) {
                    name_index[index as usize] = Some((name.parent_mft_index, name.name.clone()));
                }
            }
            if let Some(p) = progress {
                let off = mft_base.saturating_add(index * record_size as u64);
                let end = (off + record_size as u64).min(image_len);
                if end > off {
                    p.on_region(off, end, RegionKind::Indexed);
                }
                let done = mft_base.saturating_add((index + 1) * record_size as u64);
                p.on_bytes(done.min(image_len), image_len);
            }
        }

        let bitmap = load_bitmap(&mut device, &boot, record_size)?;

        if let Some(p) = progress {
            p.on_bytes(image_len.min(mft_end), image_len);
        }

        Ok(Self {
            device,
            boot,
            bitmap,
            name_index,
        })
    }

    pub fn boot(&self) -> &BootSector {
        &self.boot
    }

    pub fn scan_deleted(&mut self) -> Result<Vec<DeletedEntry>> {
        self.scan_deleted_with_progress(None)
    }

    pub fn scan_deleted_with_progress(
        &mut self,
        progress: Option<&dyn ScanProgress>,
    ) -> Result<Vec<DeletedEntry>> {
        let record_size = self.boot.mft_record_size() as usize;
        let entry_count = self.name_index.len();
        let image_len = self.device.total_sectors() * self.device.sector_size();
        let mft_base = self.boot.mft_byte_offset();
        let mut results = Vec::new();

        for index in 0..entry_count as u64 {
            if let Some(p) = progress {
                let off = mft_base.saturating_add(index * record_size as u64);
                let end = (off + record_size as u64).min(image_len);
                if end > off {
                    p.on_region(off, end, RegionKind::Scanned);
                }
                let done = mft_base.saturating_add((index + 1) * record_size as u64);
                p.on_bytes(done.min(image_len), image_len);
            }

            if index <= SYSTEM_ENTRY_MAX {
                continue;
            }

            let entry = match read_mft_entry(&mut self.device, &self.boot, index, record_size) {
                Ok(e) => e,
                Err(_) => continue,
            };

            if !entry.is_deleted || entry.is_directory {
                continue;
            }

            let Some(data) = entry.data_attribute.as_ref() else {
                continue;
            };

            let Some(name_attr) = best_file_name(&entry.file_names) else {
                continue;
            };

            let path = build_path(index, &self.name_index);
            let recoverability = self.check_recoverability(data);

            results.push(DeletedEntry {
                mft_index: index,
                path,
                file_name: name_attr.name.clone(),
                size: data.data_size,
                recoverability,
                modified: entry.standard_info.as_ref().map(|s| s.modified),
            });
        }

        if let Some(p) = progress {
            p.on_bytes(image_len, image_len);
        }

        results.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(results)
    }

    pub fn read_file_data(&mut self, mft_index: u64) -> Result<Vec<u8>> {
        let record_size = self.boot.mft_record_size() as usize;
        let entry = read_mft_entry(&mut self.device, &self.boot, mft_index, record_size)?;
        let data = entry
            .data_attribute
            .as_ref()
            .ok_or_else(|| NtfsError::Internal("missing $DATA".into()))?;

        if self.check_recoverability(data) != Recoverability::Recoverable {
            return Err(NtfsError::Internal(
                "file clusters reallocated or unavailable".into(),
            ));
        }

        read_attribute_data(&mut self.device, &self.boot, data)
    }

    fn check_recoverability(&self, data: &AttributeValue) -> Recoverability {
        if data.resident {
            return Recoverability::Recoverable;
        }
        if data.runs.is_empty() {
            return Recoverability::NoData;
        }
        if self.bitmap.is_empty() {
            return Recoverability::Recoverable;
        }
        for run in &data.runs {
            for cluster in run.lcn..run.lcn + run.cluster_count {
                if is_cluster_allocated(&self.bitmap, cluster) {
                    return Recoverability::ClusterReallocated;
                }
            }
        }
        Recoverability::Recoverable
    }
}

fn estimate_mft_entries(boot: &BootSector, volume_bytes: u64) -> usize {
    let record_size = boot.mft_record_size().max(1024);
    let mft_bytes = volume_bytes.saturating_sub(boot.mft_byte_offset());
    let estimated = (mft_bytes / record_size).min(65536) as usize;
    estimated.max(256)
}

fn read_mft_entry<D: BlockDevice>(
    device: &mut D,
    boot: &BootSector,
    index: u64,
    record_size: usize,
) -> Result<MftEntry> {
    let offset = boot.mft_byte_offset() + index * record_size as u64;
    let mut buf = vec![0u8; record_size];
    device.read_bytes(offset, &mut buf).map_err(NtfsError::Io)?;
    fixup_mft_record(&mut buf, boot.bytes_per_sector as usize);
    parse_mft_entry(index, &buf)
}

fn load_bitmap<D: BlockDevice>(
    device: &mut D,
    boot: &BootSector,
    record_size: usize,
) -> Result<Vec<u8>> {
    const BITMAP_MFT_INDEX: u64 = 6;
    let entry = read_mft_entry(device, boot, BITMAP_MFT_INDEX, record_size)?;
    let Some(data) = entry.data_attribute else {
        return Err(NtfsError::BitmapUnavailable);
    };
    read_attribute_data(device, boot, &data)
}

fn is_cluster_allocated(bitmap: &[u8], cluster: u64) -> bool {
    let byte_index = (cluster / 8) as usize;
    let bit = cluster % 8;
    if byte_index >= bitmap.len() {
        return false;
    }
    (bitmap[byte_index] >> bit) & 1 == 1
}

fn build_path(index: u64, name_index: &[Option<(u64, String)>]) -> String {
    let Some((parent, name)) = name_index.get(index as usize).and_then(|v| v.clone()) else {
        return format!("\\?\\mft-{index}");
    };

    let mut parts = vec![name];
    let mut current = parent;
    let mut guard = 0usize;

    while current != ROOT_MFT_INDEX && guard < 64 {
        guard += 1;
        let Some((parent, name)) = name_index.get(current as usize).and_then(|v| v.clone()) else {
            parts.push(format!("mft-{current}"));
            break;
        };
        parts.push(name);
        current = parent;
    }

    parts.reverse();
    format!("\\{}", parts.join("\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_path_root_file() {
        let mut index = vec![None; 64];
        index[5] = Some((5, ".".into())); // root self-ref simplified
        index[42] = Some((5, "file.txt".into()));
        let path = build_path(42, &index);
        assert!(path.contains("file.txt"));
    }
}
