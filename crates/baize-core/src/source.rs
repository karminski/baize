use crate::error::{CoreError, Result};
use baize_io::{normalize_windows_volume, validate_source, IoError};
use std::path::{Path, PathBuf};

/// User-facing recovery input (image file or live Windows volume).
#[derive(Debug, Clone)]
pub struct RecoverySource {
    display: String,
    path: PathBuf,
}

impl RecoverySource {
    pub fn from_image(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let display = path.display().to_string();
        Self { display, path }
    }

    pub fn from_device(user_input: &str, open_path: PathBuf) -> Self {
        Self {
            display: user_input.trim().to_string(),
            path: open_path,
        }
    }

    pub fn display_name(&self) -> &str {
        &self.display
    }

    pub fn open_path(&self) -> &Path {
        &self.path
    }

    pub fn validate(&self) -> Result<()> {
        ensure_source_accessible(&self.path)
    }
}

pub fn parse_device_source(user_input: &str) -> Result<RecoverySource> {
    let open_path = normalize_windows_volume(user_input).map_err(CoreError::Io)?;
    let source = RecoverySource::from_device(user_input, open_path);
    source.validate()?;
    Ok(source)
}

pub fn ensure_source_accessible(path: &Path) -> Result<()> {
    validate_source(path).map_err(map_source_error)
}

fn map_source_error(err: IoError) -> CoreError {
    match err {
        IoError::SourceNotAccessible(path) => CoreError::SourceNotFound(path),
        other => CoreError::Io(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_source_normalizes_open_path() {
        let src = RecoverySource::from_device("h:", PathBuf::from(r"\\.\H:"));
        assert_eq!(src.display_name(), "h:");
        assert_eq!(src.open_path(), Path::new(r"\\.\H:"));
    }
}
