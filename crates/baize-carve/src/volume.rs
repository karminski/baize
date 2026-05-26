use crate::error::Result;
use crate::scanner::{scan_device, CarvedBlob};
use baize_io::{BlockDevice, ImageReader};

pub struct CarveVolume<D: BlockDevice> {
    device: D,
    blobs: Vec<CarvedBlob>,
}

impl CarveVolume<ImageReader> {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let device = ImageReader::open(path).map_err(crate::error::CarveError::Io)?;
        Self::open_device(device)
    }
}

impl<D: BlockDevice> CarveVolume<D> {
    pub fn open_device(mut device: D) -> Result<Self> {
        let blobs = scan_device(&mut device)?;
        Ok(Self { device, blobs })
    }

    pub fn blobs(&self) -> &[CarvedBlob] {
        &self.blobs
    }

    pub fn scan(&self) -> Result<Vec<CarvedBlob>> {
        Ok(self.blobs.clone())
    }

    pub fn read_blob(&mut self, offset: u64, size: u64) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; size as usize];
        self.device.read_bytes(offset, &mut buf)?;
        Ok(buf)
    }
}
