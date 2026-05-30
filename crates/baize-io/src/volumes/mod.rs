mod probe;

#[cfg(windows)]
mod windows;

use crate::{IoError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use probe::{classify_target, probe_image, probe_target, ProbeResult, TargetKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub device_path: String,
    pub display_name: String,
    pub letter: Option<String>,
    pub label: Option<String>,
    pub fs_type: Option<String>,
    /// `fixed`, `removable`, etc. (not a filesystem name)
    pub drive_kind: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub accessible: bool,
    pub is_live_volume: bool,
}

/// List mounted volumes (Windows) or return empty on other platforms.
pub fn list_volumes() -> Result<Vec<VolumeInfo>> {
    #[cfg(windows)]
    {
        return windows::list_volumes();
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

/// Validate an image file path exists and has non-zero size.
pub fn validate_image_path(path: impl AsRef<Path>) -> Result<ImageInfo> {
    let path = path.as_ref();
    if !path.exists() {
        return Err(IoError::SourceNotAccessible(path.display().to_string()));
    }
    let meta = std::fs::metadata(path).map_err(IoError::Io)?;
    if !meta.is_file() {
        return Err(IoError::InvalidSourcePath(format!(
            "not a file: {}",
            path.display()
        )));
    }
    if meta.len() == 0 {
        return Err(IoError::InvalidSourcePath(format!(
            "image file is empty: {}",
            path.display()
        )));
    }
    Ok(ImageInfo {
        path: path.display().to_string(),
        size_bytes: meta.len(),
        last_used_at_ms: None,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageInfo {
    pub path: String,
    pub size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used_at_ms: Option<u64>,
}

/// Recent history (persisted) plus optional folder discovery fill.
pub fn list_recent_images(max: usize) -> Vec<ImageInfo> {
    crate::recent_store::list_recent_images_merged(max)
}

/// Shallow scan of common user folders for image files (no persistence).
pub fn discover_images_in_user_folders(max: usize) -> Vec<ImageInfo> {
    let mut out = Vec::new();
    let roots = recent_search_roots();
    for root in roots {
        scan_images_dir(&root, 2, &mut out, max);
        if out.len() >= max {
            break;
        }
    }
    out.truncate(max);
    out
}

fn recent_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(home) = std::env::var("USERPROFILE") {
        let home = PathBuf::from(home);
        for sub in ["Downloads", "Documents", "Desktop"] {
            let p = home.join(sub);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    roots
}

fn scan_images_dir(dir: &Path, depth: u32, out: &mut Vec<ImageInfo>, max: usize) {
    if out.len() >= max || depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= max {
            break;
        }
        let path = entry.path();
        if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let ext = ext.to_ascii_lowercase();
                if ext == "img" || ext == "dd" || ext == "raw" {
                    if let Ok(meta) = entry.metadata() {
                        if meta.len() > 0 {
                            out.push(ImageInfo {
                                path: path.display().to_string(),
                                size_bytes: meta.len(),
                                last_used_at_ms: None,
                            });
                        }
                    }
                }
            }
        } else if path.is_dir() && depth > 1 {
            scan_images_dir(&path, depth - 1, out, max);
        }
    }
}
