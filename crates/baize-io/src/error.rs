use thiserror::Error;

#[derive(Debug, Error)]
pub enum IoError {
    #[error("sector {sector} out of range (total {total})")]
    SectorOutOfRange { sector: u64, total: u64 },

    #[error("invalid sector size: {0}")]
    InvalidSectorSize(u64),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, IoError>;
