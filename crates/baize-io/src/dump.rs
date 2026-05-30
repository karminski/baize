use crate::{BlockDevice, IoError, Result, ScanProgress};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Default read/write buffer size (4 MiB).
pub const DEFAULT_DUMP_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Extra headroom required on the destination volume beyond image size.
pub const DUMP_SPACE_MARGIN_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DumpOptions {
    pub buffer_bytes: usize,
    pub preallocate: bool,
}

impl Default for DumpOptions {
    fn default() -> Self {
        Self {
            buffer_bytes: DEFAULT_DUMP_BUFFER_BYTES,
            preallocate: true,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DumpResult {
    pub source_path: PathBuf,
    pub output_path: PathBuf,
    pub sector_size: u64,
    pub total_bytes: u64,
    pub sha256: Option<String>,
    #[serde(skip)]
    pub elapsed: Duration,
    pub elapsed_ms: u64,
}

/// Copy all sectors from `source` into a raw image at `output`.
pub fn dump_block_device(
    source: &mut impl BlockDevice,
    source_path: &Path,
    output: &Path,
    opts: &DumpOptions,
    progress: Option<&dyn ScanProgress>,
    hash: bool,
) -> Result<DumpResult> {
    if output.exists() {
        return Err(IoError::OutputAlreadyExists {
            path: output.display().to_string(),
        });
    }

    let sector_size = source.sector_size();
    if sector_size == 0 {
        return Err(IoError::InvalidSectorSize(sector_size));
    }

    let total_sectors = source.total_sectors();
    let total_bytes = total_sectors.saturating_mul(sector_size);
    if total_bytes == 0 {
        return Err(IoError::SectorOutOfRange {
            sector: 0,
            total: 0,
        });
    }

    let needed = total_bytes.saturating_add(DUMP_SPACE_MARGIN_BYTES);
    let available = available_bytes_for_path(output)?;
    if available < needed {
        return Err(IoError::InsufficientDiskSpace { needed, available });
    }

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let started = Instant::now();
    let mut outfile = File::create(output)?;
    if opts.preallocate {
        outfile.set_len(total_bytes)?;
    }

    if let Some(p) = progress {
        p.on_bytes(0, total_bytes);
    }

    let buffer_bytes = opts.buffer_bytes.max(sector_size as usize);
    let sectors_per_chunk = (buffer_bytes as u64 / sector_size).max(1);
    let chunk_bytes = (sectors_per_chunk * sector_size) as usize;
    let mut buf = vec![0u8; chunk_bytes];
    let mut hasher = hash.then(Sha256::new);
    let mut sector = 0u64;
    let mut bytes_done = 0u64;

    let dump_result = (|| -> Result<()> {
        while sector < total_sectors {
            let remaining = total_sectors - sector;
            let count = remaining.min(sectors_per_chunk);
            let byte_len = (count * sector_size) as usize;
            source.read_sectors(sector, count, &mut buf)?;
            outfile.write_all(&buf[..byte_len])?;
            if let Some(ref mut h) = hasher {
                h.update(&buf[..byte_len]);
            }
            sector += count;
            bytes_done = sector.saturating_mul(sector_size).min(total_bytes);
            if let Some(p) = progress {
                p.on_bytes(bytes_done, total_bytes);
            }
        }
        outfile.sync_all()?;
        Ok(())
    })();

    if dump_result.is_err() {
        let _ = fs::remove_file(output);
        return dump_result.map(|_| unreachable!());
    }

    if let Some(p) = progress {
        p.on_bytes(total_bytes, total_bytes);
    }

    let elapsed = started.elapsed();
    Ok(DumpResult {
        source_path: source_path.to_path_buf(),
        output_path: output.to_path_buf(),
        sector_size,
        total_bytes,
        sha256: hasher.map(|h| hex::encode(h.finalize())),
        elapsed,
        elapsed_ms: elapsed.as_millis() as u64,
    })
}

/// Re-read `output` and compare its SHA256 digest to `expected`.
pub fn verify_dump_sha256(output: &Path, expected: &str) -> Result<()> {
    let actual = sha256_file(output)?;
    if actual != expected {
        return Err(IoError::VerifyMismatch {
            expected: expected.to_string(),
            actual,
        });
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; DEFAULT_DUMP_BUFFER_BYTES];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn available_bytes_for_path(path: &Path) -> Result<u64> {
    let target = if path.as_os_str().is_empty() {
        PathBuf::from(".")
    } else if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_path_buf()
    };

    available_bytes_on_volume(&target)
}

#[cfg(windows)]
fn available_bytes_on_volume(path: &Path) -> Result<u64> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let root = path
        .components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into());
    let root = if root.ends_with(':') {
        format!(r"{root}\")
    } else if root == "." {
        std::env::current_dir()
            .map_err(IoError::Io)?
            .to_string_lossy()
            .chars()
            .next()
            .map(|c| format!(r"{c}:\"))
            .unwrap_or_else(|| r".\".into())
    } else {
        root
    };

    let wide = OsStr::new(&root)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut free = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free),
            None,
            None,
        )
        .map_err(|e| IoError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;
    }
    Ok(free)
}

#[cfg(not(windows))]
fn available_bytes_on_volume(path: &Path) -> Result<u64> {
    use std::ffi::CString;

    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let c_path = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| {
        IoError::InvalidSourcePath("path contains interior nul byte".into())
    })?;

    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(IoError::Io(std::io::Error::last_os_error()));
    }
    Ok(stat.f_bavail as u64 * stat.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImageReader;
    use std::io::Write;
    use tempfile::TempDir;

    fn write_fixture_image(sectors: u64) -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("source.img");
        let mut file = File::create(&path).unwrap();
        let data: Vec<u8> = (0..(sectors * 512)).map(|i| (i % 256) as u8).collect();
        file.write_all(&data).unwrap();
        (dir, path)
    }

    #[test]
    fn dump_round_trip_matches_source() {
        let (_dir, source_path) = write_fixture_image(8);
        let out_dir = TempDir::new().unwrap();
        let output = out_dir.path().join("dump.img");

        let mut source = ImageReader::open(&source_path).unwrap();
        let result = dump_block_device(
            &mut source,
            &source_path,
            &output,
            &DumpOptions::default(),
            None,
            false,
        )
        .unwrap();

        assert_eq!(result.total_bytes, 8 * 512);
        let mut expected = ImageReader::open(&source_path).unwrap();
        let mut actual = ImageReader::open(&output).unwrap();
        assert_eq!(expected.total_sectors(), actual.total_sectors());

        let mut buf_a = [0u8; 512];
        let mut buf_b = [0u8; 512];
        for sector in 0..expected.total_sectors() {
            expected.read_sector(sector, &mut buf_a).unwrap();
            actual.read_sector(sector, &mut buf_b).unwrap();
            assert_eq!(buf_a, buf_b, "sector {sector} mismatch");
        }
    }

    #[test]
    fn dump_sha256_and_verify() {
        let (_dir, source_path) = write_fixture_image(4);
        let out_dir = TempDir::new().unwrap();
        let output = out_dir.path().join("dump.img");

        let mut source = ImageReader::open(&source_path).unwrap();
        let result = dump_block_device(
            &mut source,
            &source_path,
            &output,
            &DumpOptions::default(),
            None,
            true,
        )
        .unwrap();

        let digest = result.sha256.expect("sha256");
        verify_dump_sha256(&output, &digest).unwrap();
    }

    #[test]
    fn dump_rejects_existing_output() {
        let (_dir, source_path) = write_fixture_image(2);
        let out_dir = TempDir::new().unwrap();
        let output = out_dir.path().join("dump.img");
        File::create(&output).unwrap();

        let mut source = ImageReader::open(&source_path).unwrap();
        let err = dump_block_device(
            &mut source,
            &source_path,
            &output,
            &DumpOptions::default(),
            None,
            false,
        )
        .unwrap_err();

        assert!(matches!(err, IoError::OutputAlreadyExists { .. }));
    }

    #[test]
    fn dump_removes_partial_file_on_read_failure() {
        let out_dir = TempDir::new().unwrap();
        let output = out_dir.path().join("dump.img");

        struct FailingDevice {
            sector_size: u64,
            total_sectors: u64,
        }

        impl BlockDevice for FailingDevice {
            fn sector_size(&self) -> u64 {
                self.sector_size
            }

            fn total_sectors(&self) -> u64 {
                self.total_sectors
            }

            fn read_sectors(
                &mut self,
                _sector: u64,
                _count: u64,
                _buf: &mut [u8],
            ) -> Result<()> {
                Err(IoError::Io(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "simulated read failure",
                )))
            }
        }

        let mut source = FailingDevice {
            sector_size: 512,
            total_sectors: 4,
        };
        let _ = dump_block_device(
            &mut source,
            Path::new(r"\\.\X:"),
            &output,
            &DumpOptions::default(),
            None,
            false,
        );

        assert!(!output.exists());
    }
}
