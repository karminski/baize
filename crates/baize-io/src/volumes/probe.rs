use crate::source::{classify_source, is_windows_volume_path, normalize_windows_volume, SourceKind};
use crate::volumes::validate_image_path;
use crate::{open_read_only, BlockDevice, IoError, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    WindowsVolume,
    ImageFile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeResult {
    pub found: bool,
    pub target_kind: TargetKind,
    pub display_name: String,
    pub open_path: String,
    /// OS-reported filesystem, e.g. `NTFS`, `exFAT`.
    pub fs_type: Option<String>,
    pub ntfs: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_live_volume: bool,
    pub accessible: bool,
    pub warnings: Vec<String>,
}

pub fn probe_target(path: impl AsRef<Path>) -> Result<ProbeResult> {
    let path = path.as_ref();
    if is_windows_volume_path(path) || looks_like_drive_letter(path) {
        return probe_volume(path);
    }
    probe_image(path)
}

fn looks_like_drive_letter(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let s = s.trim().trim_end_matches(['\\', '/']);
    s.len() == 2 && s.as_bytes()[1] == b':'
}

pub fn probe_image(path: impl AsRef<Path>) -> Result<ProbeResult> {
    let path = path.as_ref();
    let info = validate_image_path(path)?;
    let mut warnings = Vec::new();
    let mut ntfs = false;
    match open_read_only(path) {
        Ok(mut dev) => {
            let total_bytes = dev.total_sectors() * dev.sector_size();
            let mut boot = vec![0u8; 512];
            if dev.read_bytes(0, &mut boot).is_ok() {
                ntfs = boot.len() >= 7 && &boot[3..7] == b"NTFS";
            }
            if !ntfs {
                warnings.push(
                    "This image does not look like NTFS. Recovery may find nothing.".into(),
                );
            }
            return Ok(ProbeResult {
                found: true,
                target_kind: TargetKind::ImageFile,
                display_name: path.display().to_string(),
                open_path: path.display().to_string(),
                fs_type: if ntfs { Some("NTFS".into()) } else { None },
                ntfs,
                total_bytes,
                free_bytes: 0,
                is_live_volume: false,
                accessible: true,
                warnings,
            });
        }
        Err(e) => {
            warnings.push(format!("Cannot open image: {e}"));
            Ok(ProbeResult {
                found: true,
                target_kind: TargetKind::ImageFile,
                display_name: info.path.clone(),
                open_path: info.path,
                fs_type: None,
                ntfs: false,
                total_bytes: info.size_bytes,
                free_bytes: 0,
                is_live_volume: false,
                accessible: false,
                warnings,
            })
        }
    }
}

fn probe_volume(path: &Path) -> Result<ProbeResult> {
    let normalized = normalize_windows_volume(path.to_string_lossy().as_ref())?;
    let display = crate::source::drive_letter_for_display(&normalized)
        .unwrap_or_else(|| normalized.display().to_string());

    let mut warnings = Vec::new();

    let vols = crate::volumes::list_volumes()?;
    let letter = crate::source::drive_letter_for_display(&normalized);
    let meta = vols.iter().find(|v| {
        v.device_path.eq_ignore_ascii_case(&normalized.display().to_string())
            || letter
                .as_ref()
                .zip(v.letter.as_ref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    });

    let (total_bytes, free_bytes, fs_type, accessible) = if let Some(v) = meta {
        if v.free_bytes > 0 && v.total_bytes > 0 {
            let used_pct = 100.0 - (v.free_bytes as f64 / v.total_bytes as f64 * 100.0);
            if used_pct > 5.0 {
                warnings.push(format!(
                    "Drive {display} appears to contain data ({used_pct:.0}% used). Continue only if you understand this is read-only scan."
                ));
            }
        }
        if !v.accessible {
            warnings.push(
                "Cannot open this drive. Try running as Administrator.".into(),
            );
        }
        (
            v.total_bytes,
            v.free_bytes,
            v.fs_type.clone(),
            v.accessible,
        )
    } else {
        warnings.push(format!("Drive {display} was not found or is not ready."));
        (0, 0, None, false)
    };

    let mut ntfs = fs_type
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("NTFS"));
    let mut found = accessible;

    if accessible {
        match open_read_only(&normalized) {
            Ok(mut dev) => {
                let total = dev.total_sectors() * dev.sector_size();
                let mut boot = vec![0u8; 512];
                if dev.read_bytes(0, &mut boot).is_ok() {
                    ntfs = boot.len() >= 7 && &boot[3..7] == b"NTFS";
                }
                return Ok(ProbeResult {
                    found: true,
                    target_kind: TargetKind::WindowsVolume,
                    display_name: display,
                    open_path: normalized.display().to_string(),
                    fs_type: fs_type.clone(),
                    ntfs,
                    total_bytes: if total_bytes > 0 { total_bytes } else { total },
                    free_bytes,
                    is_live_volume: true,
                    accessible: true,
                    warnings,
                });
            }
            Err(IoError::VolumeAccessDenied { path, detail }) => {
                warnings.push(format!("Access denied for {path}: {detail}"));
                found = false;
            }
            Err(e) => {
                warnings.push(format!("Cannot open volume: {e}"));
                found = false;
            }
        }
    }

    if !ntfs {
        warnings.push(format!(
            "Drive {display} is not NTFS (found {:?}). Baize only supports NTFS recovery.",
            fs_type
        ));
    }

    Ok(ProbeResult {
        found,
        target_kind: TargetKind::WindowsVolume,
        display_name: display,
        open_path: normalized.display().to_string(),
        fs_type,
        ntfs,
        total_bytes,
        free_bytes,
        is_live_volume: true,
        accessible,
        warnings,
    })
}

pub fn classify_target(path: &Path) -> Result<TargetKind> {
    match classify_source(path) {
        SourceKind::File => Ok(TargetKind::ImageFile),
        SourceKind::WindowsVolume => Ok(TargetKind::WindowsVolume),
    }
}
