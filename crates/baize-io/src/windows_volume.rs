use crate::{IoError, Result};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::os::windows::fs::FileExt;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceW,
    OPEN_EXISTING,
};

/// NTFS logical sector size for `\\.\X:` volume handles.
const VOLUME_LOGICAL_SECTOR_SIZE: u64 = 512;

/// Raw read-only access to a mounted Windows volume (`\\.\X:`).
pub struct WindowsVolumeReader {
    file: File,
    path: PathBuf,
    sector_size: u64,
    total_sectors: u64,
}

impl WindowsVolumeReader {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = open_volume_file(&path)?;
        let geometry = query_volume_geometry(&path)?;
        let sector_size = geometry.bytes_per_sector.max(VOLUME_LOGICAL_SECTOR_SIZE);
        let total_bytes = geometry.total_bytes;
        if total_bytes < sector_size {
            return Err(IoError::InvalidSourcePath(format!(
                "volume too small: {}",
                path.display()
            )));
        }
        let total_sectors = total_bytes / sector_size;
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

impl crate::BlockDevice for WindowsVolumeReader {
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

        let offset = sector * self.sector_size;
        let slice = &mut buf[..expected];
        let read = self
            .file
            .seek_read(slice, offset)
            .map_err(|err| map_read_error(&self.path, err))?;
        if read != expected {
            return Err(IoError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!(
                    "short read on {} at offset {offset}: expected {expected}, got {read}",
                    self.path.display()
                ),
            )));
        }
        Ok(())
    }
}

struct VolumeGeometry {
    bytes_per_sector: u64,
    total_bytes: u64,
}

fn open_volume_file(path: &Path) -> Result<File> {
    let wide = encode_wide(&path.to_string_lossy());
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|err| map_create_file_error(path, err))?;

    // SAFETY: handle is valid and owned by this module until dropped.
    unsafe { Ok(File::from_raw_handle(handle.0 as _)) }
}

fn query_volume_geometry(path: &Path) -> Result<VolumeGeometry> {
    use crate::source::drive_letter_for_display;

    let root = drive_letter_for_display(path)
        .map(|d| format!(r"{d}\"))
        .ok_or_else(|| IoError::InvalidSourcePath(path.display().to_string()))?;
    let wide = encode_wide(&root);
    let mut sectors_per_cluster = 0u32;
    let mut bytes_per_sector = 0u32;
    let mut number_of_free_clusters = 0u32;
    let mut total_number_of_clusters = 0u32;
    unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(wide.as_ptr()),
            Some(&mut sectors_per_cluster),
            Some(&mut bytes_per_sector),
            Some(&mut number_of_free_clusters),
            Some(&mut total_number_of_clusters),
        )
        .map_err(|e| IoError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;
    }

    if bytes_per_sector == 0 || sectors_per_cluster == 0 {
        return Err(IoError::InvalidSectorSize(bytes_per_sector as u64));
    }

    let bps = bytes_per_sector as u64;
    let spc = sectors_per_cluster as u64;
    let total_bytes = bps
        .saturating_mul(spc)
        .saturating_mul(total_number_of_clusters as u64);

    if total_bytes == 0 {
        // Fallback for some removable media where cluster count is unavailable.
        let mut file = open_volume_file(path)?;
        let size = file
            .seek(SeekFrom::End(0))
            .map_err(|err| map_read_error(path, err))?;
        return Ok(VolumeGeometry {
            bytes_per_sector: bps.max(VOLUME_LOGICAL_SECTOR_SIZE),
            total_bytes: size,
        });
    }

    Ok(VolumeGeometry {
        bytes_per_sector: bps,
        total_bytes,
    })
}

fn map_create_file_error(path: &Path, err: windows::core::Error) -> IoError {
    let raw = err.code().0 as u32;
    if raw == 5 {
        IoError::VolumeAccessDenied {
            path: path.display().to_string(),
            detail: err.to_string(),
        }
    } else {
        IoError::SourceNotAccessible(format!("{}: {err}", path.display()))
    }
}

fn map_read_error(path: &Path, err: std::io::Error) -> IoError {
    if err.raw_os_error() == Some(5) {
        IoError::VolumeAccessDenied {
            path: path.display().to_string(),
            detail: err.to_string(),
        }
    } else {
        IoError::Io(err)
    }
}

fn encode_wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::normalize_windows_volume;

    #[test]
    fn volume_geometry_query_does_not_panic_on_missing_drive() {
        let path = normalize_windows_volume("Z:").unwrap();
        let _ = query_volume_geometry(&path);
    }
}
