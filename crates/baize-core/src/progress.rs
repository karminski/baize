pub use baize_io::{RegionKind, ScanProgress};

/// Back-compat alias used by orchestration and CLI.
pub trait ByteProgress: ScanProgress {}

impl<T: ScanProgress> ByteProgress for T {}
