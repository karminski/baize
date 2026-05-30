use crate::{IoError, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    File,
    WindowsVolume,
}

/// Returns true if `path` looks like a Windows live volume path (`H:`, `H:\`, `\\.\H:`).
pub fn is_windows_volume_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let s = s.trim();
    if let Some(rest) = s.strip_prefix(r"\\.\\") {
        return is_bare_drive_letter(rest.trim_end_matches(['\\', '/']));
    }
    if let Some(rest) = s.strip_prefix(r"\\.\") {
        return is_bare_drive_letter(rest.trim_end_matches(['\\', '/']));
    }
    is_bare_drive_letter(s.trim_end_matches(['\\', '/']))
}

fn is_bare_drive_letter(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(letter) = chars.next() else {
        return false;
    };
    if !letter.is_ascii_alphabetic() {
        return false;
    }
    if chars.next() != Some(':') {
        return false;
    }
    chars.next().is_none()
}

/// Normalize `H:`, `H:\`, or `\\.\H:` to `\\.\H:`.
pub fn normalize_windows_volume(input: &str) -> Result<PathBuf> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(IoError::InvalidSourcePath(
            "device path must not be empty".into(),
        ));
    }

    let drive_part = if let Some(rest) = trimmed.strip_prefix(r"\\.\\") {
        rest.trim_end_matches(['\\', '/'])
    } else if let Some(rest) = trimmed.strip_prefix(r"\\.\") {
        rest.trim_end_matches(['\\', '/'])
    } else {
        trimmed.trim_end_matches(['\\', '/'])
    };

    let upper = drive_part.to_ascii_uppercase();
    let mut chars = upper.chars();
    let letter = chars
        .next()
        .ok_or_else(|| IoError::InvalidSourcePath(format!("invalid device path: {input}")))?;
    if !letter.is_ascii_alphabetic() {
        return Err(IoError::InvalidSourcePath(format!(
            "expected drive letter like H:, got: {input}"
        )));
    }
    if chars.next() != Some(':') {
        return Err(IoError::InvalidSourcePath(format!(
            "expected drive letter like H:, got: {input}"
        )));
    }
    if chars.next().is_some() {
        return Err(IoError::InvalidSourcePath(format!(
            "expected single drive letter volume, got: {input}"
        )));
    }

    Ok(PathBuf::from(format!(
        r"\\.\{}:",
        letter.to_ascii_uppercase()
    )))
}

pub fn classify_source(path: &Path) -> SourceKind {
    if is_windows_volume_path(path) {
        SourceKind::WindowsVolume
    } else {
        SourceKind::File
    }
}

pub fn drive_letter_for_display(path: &Path) -> Option<String> {
    let normalized = if is_windows_volume_path(path) {
        path.to_string_lossy().to_string()
    } else {
        return None;
    };
    let rest = normalized.strip_prefix(r"\\.\")?;
    let letter = rest.chars().next()?;
    Some(format!("{letter}:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_drive_letter_forms() {
        let a = normalize_windows_volume("H:").unwrap();
        let b = normalize_windows_volume("h:\\").unwrap();
        let c = normalize_windows_volume(r"\\.\H:").unwrap();
        assert_eq!(a, PathBuf::from(r"\\.\H:"));
        assert_eq!(b, a);
        assert_eq!(c, a);
    }

    #[test]
    fn rejects_invalid_device_paths() {
        assert!(normalize_windows_volume("").is_err());
        assert!(normalize_windows_volume("PhysicalDrive0").is_err());
        assert!(normalize_windows_volume("HH:").is_err());
    }

    #[test]
    fn detects_volume_paths() {
        assert!(is_windows_volume_path(Path::new("H:")));
        assert!(is_windows_volume_path(Path::new(r"H:\")));
        assert!(is_windows_volume_path(Path::new(r"\\.\H:")));
        assert!(!is_windows_volume_path(Path::new("backup.img")));
        assert!(!is_windows_volume_path(Path::new(r"Z:\works\foo.img")));
    }
}
