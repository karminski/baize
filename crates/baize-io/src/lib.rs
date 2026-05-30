mod device;
mod dump;
mod error;
mod image;
mod log_progress;
mod multi_progress;
mod paths;
mod recent_store;
mod scan_progress;
mod source;
mod volumes;

#[cfg(windows)]
mod windows_volume;

pub use device::{open_read_only, validate_source, ReadOnlyDevice};
pub use dump::{
    dump_block_device, verify_dump_sha256, DumpOptions, DumpResult, DEFAULT_DUMP_BUFFER_BYTES,
    DUMP_SPACE_MARGIN_BYTES,
};
pub use error::{IoError, Result};
pub use image::ImageReader;
pub use log_progress::LogScanProgress;
pub use multi_progress::MultiScanProgress;
pub use scan_progress::{RegionKind, ScanProgress};
pub use paths::{default_recover_output_base, recover_output_base_path};
pub use recent_store::record_recent_image;
pub use volumes::{
    classify_target, discover_images_in_user_folders, list_recent_images, list_volumes, probe_image,
    probe_target, validate_image_path, ImageInfo, ProbeResult, TargetKind, VolumeInfo,
};
pub use source::{
    classify_source, drive_letter_for_display, is_windows_volume_path, normalize_windows_volume,
    SourceKind,
};

use std::io;

/// Read-only block device abstraction.
pub trait BlockDevice {
    fn sector_size(&self) -> u64;
    fn total_sectors(&self) -> u64;

    fn read_sector(&mut self, sector: u64, buf: &mut [u8]) -> Result<()> {
        self.read_sectors(sector, 1, buf)
    }

    fn read_sectors(&mut self, sector: u64, count: u64, buf: &mut [u8]) -> Result<()>;

    fn bytes_per_sector(&self) -> u64 {
        self.sector_size()
    }

    fn read_bytes(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let sector_size = self.sector_size();
        let start_sector = offset / sector_size;
        let sector_offset = (offset % sector_size) as usize;
        let total = buf.len();

        if sector_offset == 0 && total % sector_size as usize == 0 {
            let count = total as u64 / sector_size;
            return self.read_sectors(start_sector, count, buf);
        }

        let mut read = 0usize;
        let mut sector = start_sector;
        let mut sector_buf = vec![0u8; sector_size as usize];

        while read < total {
            self.read_sector(sector, &mut sector_buf)?;
            let skip = if read == 0 { sector_offset } else { 0 };
            let available = sector_size as usize - skip;
            let to_copy = (total - read).min(available);
            buf[read..read + to_copy].copy_from_slice(&sector_buf[skip..skip + to_copy]);
            read += to_copy;
            sector += 1;
        }

        Ok(())
    }
}

// Convenience bridge for callers using std::io directly.
impl From<IoError> for io::Error {
    fn from(value: IoError) -> Self {
        io::Error::new(io::ErrorKind::Other, value)
    }
}
