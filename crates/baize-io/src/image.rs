use crate::{BlockDevice, IoError, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const DEFAULT_SECTOR_SIZE: u64 = 512;

/// Raw disk image reader (`.img`, `.dd`).
pub struct ImageReader {
    file: File,
    path: PathBuf,
    sector_size: u64,
    total_sectors: u64,
}

impl ImageReader {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        let len = file.metadata()?.len();
        let sector_size = DEFAULT_SECTOR_SIZE;
        let total_sectors = len / sector_size;
        if total_sectors == 0 {
            return Err(IoError::SectorOutOfRange {
                sector: 0,
                total: 0,
            });
        }
        Ok(Self {
            file,
            path,
            sector_size,
            total_sectors,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl BlockDevice for ImageReader {
    fn sector_size(&self) -> u64 {
        self.sector_size
    }

    fn total_sectors(&self) -> u64 {
        self.total_sectors
    }

    fn read_sectors(&mut self, sector: u64, count: u64, buf: &mut [u8]) -> Result<()> {
        let expected = (count * self.sector_size) as usize;
        if buf.len() < expected {
            return Err(IoError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "buffer too small",
            )));
        }
        if sector + count > self.total_sectors {
            return Err(IoError::SectorOutOfRange {
                sector,
                total: self.total_sectors,
            });
        }
        self.file.seek(SeekFrom::Start(sector * self.sector_size))?;
        self.file.read_exact(&mut buf[..expected])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn read_sectors_from_image() {
        let mut tmp = NamedTempFile::new().unwrap();
        let data: Vec<u8> = (0..2048).map(|i| (i % 256) as u8).collect();
        tmp.write_all(&data).unwrap();
        tmp.flush().unwrap();

        let mut reader = ImageReader::open(tmp.path()).unwrap();
        assert_eq!(reader.total_sectors(), 4);

        let mut buf = [0u8; 512];
        reader.read_sector(1, &mut buf).unwrap();
        assert_eq!(buf[0], 0);
        assert_eq!(buf[1], 1);
    }
}
