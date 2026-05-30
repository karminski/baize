use crate::error::Result;
use crate::scanner::{scan_device_with_progress, CarvedBlob};
use baize_io::{open_read_only, BlockDevice, ReadOnlyDevice, ScanProgress};

pub struct CarveVolume<D: BlockDevice> {
    device: D,
    blobs: Vec<CarvedBlob>,
}

impl CarveVolume<ReadOnlyDevice> {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::open_with_progress(path, None)
    }

    pub fn open_with_progress(
        path: impl AsRef<std::path::Path>,
        progress: Option<&dyn ScanProgress>,
    ) -> Result<Self> {
        let device = open_read_only(path.as_ref()).map_err(crate::error::CarveError::Io)?;
        Self::open_device_with_progress(device, progress)
    }
}

impl<D: BlockDevice> CarveVolume<D> {
    fn open_device_with_progress(
        mut device: D,
        progress: Option<&dyn ScanProgress>,
    ) -> Result<Self> {
        let blobs = scan_device_with_progress(&mut device, progress)?;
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
