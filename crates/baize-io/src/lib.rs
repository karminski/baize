mod error;
mod image;

pub use error::{IoError, Result};
pub use image::ImageReader;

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
