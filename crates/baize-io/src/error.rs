use thiserror::Error;

#[derive(Debug, Error)]
pub enum IoError {
    #[error("sector {sector} out of range (total {total})")]
    SectorOutOfRange { sector: u64, total: u64 },

    #[error("invalid sector size: {0}")]
    InvalidSectorSize(u64),

    #[error("invalid source path: {0}")]
    InvalidSourcePath(String),

    #[error("volume access denied for {path}: try running as Administrator ({detail})")]
    VolumeAccessDenied { path: String, detail: String },

    #[error("live volume access is supported on Windows only (requested: {0})")]
    LiveVolumeUnsupported(String),

    #[error("source not found or not accessible: {0}")]
    SourceNotAccessible(String),

    #[error("output already exists: {path} (use --force to overwrite)")]
    OutputAlreadyExists { path: String },

    #[error("insufficient disk space: need {needed} bytes, {available} available")]
    InsufficientDiskSpace { needed: u64, available: u64 },

    #[error("dump verify failed: expected sha256 {expected}, got {actual}")]
    VerifyMismatch { expected: String, actual: String },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, IoError>;
