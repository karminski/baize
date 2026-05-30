use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("NTFS error: {0}")]
    Ntfs(#[from] baize_ntfs::NtfsError),

    #[error("I/O error: {0}")]
    Io(#[from] baize_io::IoError),

    #[error("source not found or not accessible: {0}")]
    SourceNotFound(String),

    #[error("scan error: {0}")]
    Scan(String),

    #[error("recover error: {0}")]
    Recover(String),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, CoreError>;
