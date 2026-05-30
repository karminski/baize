use crate::boot::BootSector;
use crate::carve::{
    carve_all_passes, carve_mft_records, dedupe_by_offset, dedupe_prefer_old_fragments,
    drop_synthetic_fragments, filter_new_fs_active, read_attribute_data, CarveOptions,
    CarvedRecord,
};
use crate::path_tree::{
    build_layer2_warnings, build_name_index, compute_tree_stats, resolve_path, OutputLayout,
    PathConfidence, TreeStats,
};
use crate::{NtfsError, Result};
use baize_io::{open_read_only, BlockDevice, ReadOnlyDevice, ScanProgress};

#[derive(Debug, Clone)]
pub struct CarvedFileEntry {
    pub disk_offset: u64,
    pub mft_index: u64,
    pub sequence: u16,
    pub file_name: String,
    pub path: String,
    pub size: u64,
    pub path_confidence: PathConfidence,
    pub output_layout: OutputLayout,
    pub flat_reason: Option<String>,
    pub modified: Option<u64>,
}

pub struct CarvedVolume<D: BlockDevice> {
    device: D,
    boot: BootSector,
    records: Vec<CarvedRecord>,
}

impl<D: BlockDevice> CarvedVolume<D> {
    pub fn records(&self) -> &[CarvedRecord] {
        &self.records
    }
}

impl CarvedVolume<ReadOnlyDevice> {
    pub fn open_carve(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::open_carve_with_options(path, CarveOptions::default())
    }

    pub fn open_carve_with_options(
        path: impl AsRef<std::path::Path>,
        opts: CarveOptions,
    ) -> Result<Self> {
        Self::open_carve_with_options_and_progress(path, opts, None)
    }

    pub fn open_carve_with_options_and_progress(
        path: impl AsRef<std::path::Path>,
        opts: CarveOptions,
        progress: Option<&dyn ScanProgress>,
    ) -> Result<Self> {
        let path = path.as_ref();
        let mut device = open_read_only(path).map_err(NtfsError::Io)?;
        let mut boot_buf = vec![0u8; 512];
        device
            .read_sector(0, &mut boot_buf)
            .map_err(NtfsError::Io)?;
        let boot = BootSector::parse(&boot_buf)?;
        let records = carve_all_passes(path, &mut device, &boot, opts, progress)?;

        Ok(Self {
            device,
            boot,
            records,
        })
    }
}

impl<D: BlockDevice> CarvedVolume<D> {
    pub fn open_carve_device(mut device: D) -> Result<Self> {
        let mut boot_buf = vec![0u8; 512];
        device
            .read_sector(0, &mut boot_buf)
            .map_err(NtfsError::Io)?;
        let boot = BootSector::parse(&boot_buf)?;
        let sector_size = boot.bytes_per_sector as usize;

        let record_size = boot.mft_record_size() as usize;
        let mft_base = boot.mft_byte_offset();

        let mut records = carve_mft_records(&mut device, record_size, sector_size, mft_base)?;
        if record_size != 4096 {
            records.extend(carve_mft_records(
                &mut device,
                4096,
                sector_size,
                mft_base,
            )?);
        }
        let records = dedupe_by_offset(records);
        let records = dedupe_prefer_old_fragments(&boot, records);
        let records = drop_synthetic_fragments(records, record_size);
        let records = filter_new_fs_active(&boot, records);

        Ok(Self {
            device,
            boot,
            records,
        })
    }

    pub fn boot(&self) -> &BootSector {
        &self.boot
    }

    pub fn record_count(&self) -> usize {
        self.records.len()
    }

    pub fn scan_files(&self) -> Result<(Vec<CarvedFileEntry>, TreeStats, Vec<String>)> {
        let name_index = build_name_index(&self.records);
        let mut files = Vec::new();
        let mut path_results = Vec::new();

        for record in &self.records {
            let Some(data) = record.entry.data_attribute.as_ref() else {
                continue;
            };

            let path_result = resolve_path(record, &name_index);
            path_results.push(path_result.clone());

            files.push(CarvedFileEntry {
                disk_offset: record.disk_offset,
                mft_index: record.mft_index,
                sequence: record.sequence,
                file_name: path_result.file_name,
                path: path_result.path,
                size: data.data_size,
                path_confidence: path_result.confidence,
                output_layout: path_result.output_layout,
                flat_reason: path_result.flat_reason,
                modified: record.entry.standard_info.as_ref().map(|s| s.modified),
            });
        }

        files.sort_by(|a, b| a.path.cmp(&b.path));
        let stats = compute_tree_stats(&path_results);
        let warnings = build_layer2_warnings(&stats);

        Ok((files, stats, warnings))
    }

    pub fn read_data_at(&mut self, disk_offset: u64) -> Result<Vec<u8>> {
        let record = self
            .records
            .iter()
            .find(|r| r.disk_offset == disk_offset)
            .ok_or_else(|| {
                NtfsError::Internal(format!("carved record not found at {disk_offset}"))
            })?;

        let data = record
            .entry
            .data_attribute
            .as_ref()
            .ok_or_else(|| NtfsError::Internal("missing $DATA".into()))?;

        read_attribute_data(&mut self.device, &self.boot, data)
    }

    pub fn read_data_by_mft_index(&mut self, mft_index: u64) -> Result<Vec<u8>> {
        let record = self
            .records
            .iter()
            .find(|r| r.mft_index == mft_index)
            .ok_or_else(|| {
                NtfsError::Internal(format!("carved record not found for mft {mft_index}"))
            })?;

        self.read_data_at(record.disk_offset)
    }
}
