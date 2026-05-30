use super::VolumeInfo;
use crate::Result;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceW, GetDriveTypeW, GetVolumeInformationW};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

pub fn list_volumes() -> Result<Vec<VolumeInfo>> {
    let mut out = Vec::new();
    for letter in b'A'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let root = format!(r"{drive}\");
        if let Some(info) = query_drive(&drive, &root) {
            out.push(info);
        }
    }
    Ok(out)
}

fn query_drive(letter: &str, root: &str) -> Option<VolumeInfo> {
    let wide_root = encode_wide(root);
    let dt = unsafe { GetDriveTypeW(PCWSTR(wide_root.as_ptr())) };
    if dt != DRIVE_FIXED && dt != DRIVE_REMOVABLE {
        return None;
    }

    let mut sectors_per_cluster = 0u32;
    let mut bytes_per_sector = 0u32;
    let mut free_clusters = 0u32;
    let mut total_clusters = 0u32;
    let space_ok = unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(wide_root.as_ptr()),
            Some(&mut sectors_per_cluster),
            Some(&mut bytes_per_sector),
            Some(&mut free_clusters),
            Some(&mut total_clusters),
        )
    }
    .is_ok();

    let (total_bytes, free_bytes) = if space_ok && bytes_per_sector > 0 && sectors_per_cluster > 0 {
        let bps = bytes_per_sector as u64;
        let spc = sectors_per_cluster as u64;
        (
            bps * spc * total_clusters as u64,
            bps * spc * free_clusters as u64,
        )
    } else {
        (0, 0)
    };

    let device_path = format!(r"\\.\{letter}");
    let fs_type = query_filesystem_name(root);
    let drive_kind = drive_kind_label(dt);
    let display = match &fs_type {
        Some(fs) => format!("{letter} ({fs}, {drive_kind})"),
        None => format!("{letter} ({drive_kind})"),
    };

    let accessible = crate::open_read_only(Path::new(&device_path)).is_ok();

    Some(VolumeInfo {
        device_path,
        display_name: display,
        letter: Some(letter.to_string()),
        label: None,
        fs_type,
        drive_kind: Some(drive_kind.to_string()),
        total_bytes,
        free_bytes,
        accessible,
        is_live_volume: true,
    })
}

/// Real filesystem name from the OS (e.g. `NTFS`, `exFAT`, `FAT32`).
fn query_filesystem_name(root: &str) -> Option<String> {
    let wide_root = encode_wide(root);
    let mut fs_name = [0u16; 64];
    let ok = unsafe {
        GetVolumeInformationW(
            PCWSTR(wide_root.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut fs_name),
        )
    }
    .is_ok();
    if !ok {
        return None;
    }
    let end = fs_name.iter().position(|&c| c == 0).unwrap_or(fs_name.len());
    let name = String::from_utf16(&fs_name[..end]).ok()?;
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn drive_kind_label(dt: u32) -> &'static str {
    match dt {
        DRIVE_REMOVABLE => "removable",
        DRIVE_FIXED => "fixed",
        _ => "other",
    }
}

fn encode_wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
