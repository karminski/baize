use thiserror::Error;

#[derive(Debug, Error)]
pub enum NtfsError {
    #[error("invalid NTFS boot sector")]
    InvalidBootSector,

    #[error("volume is not NTFS (expected NTFS OEM ID in boot sector)")]
    NotNtfsVolume,

    #[error("invalid MFT record magic at entry {entry}")]
    InvalidMftMagic { entry: u64 },

    #[error("attribute parse error at entry {entry}: {reason}")]
    AttributeParse { entry: u64, reason: String },

    #[error("data run decode error: {0}")]
    DataRun(String),

    #[error("bitmap unavailable")]
    BitmapUnavailable,

    #[error("I/O error: {0}")]
    Io(#[from] baize_io::IoError),

    #[error("internal error: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, NtfsError>;
