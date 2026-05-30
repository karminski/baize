use crate::image::ImageReader;
use crate::source::{classify_source, SourceKind};
use crate::{BlockDevice, IoError, Result};
use std::path::Path;

#[cfg(windows)]
use crate::windows_volume::WindowsVolumeReader;

/// Unified read-only block device for image files and Windows live volumes.
pub enum ReadOnlyDevice {
    File(ImageReader),
    #[cfg(windows)]
    Volume(WindowsVolumeReader),
}

impl ReadOnlyDevice {
    pub fn open(path: &Path) -> Result<Self> {
        match classify_source(path) {
            SourceKind::File => Ok(Self::File(ImageReader::open(path)?)),
            SourceKind::WindowsVolume => {
                #[cfg(windows)]
                {
                    Ok(Self::Volume(WindowsVolumeReader::open(path)?))
                }
                #[cfg(not(windows))]
                {
                    Err(IoError::LiveVolumeUnsupported(path.display().to_string()))
                }
            }
        }
    }
}

impl BlockDevice for ReadOnlyDevice {
    fn sector_size(&self) -> u64 {
        match self {
            Self::File(d) => d.sector_size(),
            #[cfg(windows)]
            Self::Volume(d) => d.sector_size(),
        }
    }

    fn total_sectors(&self) -> u64 {
        match self {
            Self::File(d) => d.total_sectors(),
            #[cfg(windows)]
            Self::Volume(d) => d.total_sectors(),
        }
    }

    fn read_sectors(&mut self, sector: u64, count: u64, buf: &mut [u8]) -> Result<()> {
        match self {
            Self::File(d) => d.read_sectors(sector, count, buf),
            #[cfg(windows)]
            Self::Volume(d) => d.read_sectors(sector, count, buf),
        }
    }
}

/// Open a read-only block device from an image file or Windows volume path.
pub fn open_read_only(path: &Path) -> Result<ReadOnlyDevice> {
    ReadOnlyDevice::open(path)
}

/// Check that a source path exists (file) or can be opened (live volume).
pub fn validate_source(path: &Path) -> Result<()> {
    match classify_source(path) {
        SourceKind::File => {
            if path.exists() {
                Ok(())
            } else {
                Err(IoError::SourceNotAccessible(path.display().to_string()))
            }
        }
        SourceKind::WindowsVolume => {
            #[cfg(windows)]
            {
                let _ = WindowsVolumeReader::open(path)?;
                Ok(())
            }
            #[cfg(not(windows))]
            {
                Err(IoError::LiveVolumeUnsupported(path.display().to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn read_only_device_reads_image_file() {
        let mut tmp = NamedTempFile::new().unwrap();
        let data: Vec<u8> = (0..1024).map(|i| (i % 256) as u8).collect();
        tmp.write_all(&data).unwrap();
        tmp.flush().unwrap();

        let mut dev = open_read_only(tmp.path()).unwrap();
        assert_eq!(dev.total_sectors(), 2);

        let mut buf = [0u8; 512];
        dev.read_sector(1, &mut buf).unwrap();
        assert_eq!(buf[0], 0);
        assert_eq!(buf[1], 1);
    }
}
