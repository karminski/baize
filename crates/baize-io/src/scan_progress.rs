/// Visual region classification for volume scan progress maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RegionKind {
    /// Bytes have been read during scan.
    Scanned = 0,
    /// Recoverable index hit (MFT record, carved blob, etc.).
    Indexed = 1,
    /// Known NTFS system area (boot, $MFT, mirror, …).
    System = 2,
}

/// Optional hook for long-running volume scans (Layer 2 carve, Layer 3 magic scan).
pub trait ScanProgress: Send + Sync {
    fn on_bytes(&self, current: u64, total: u64);
    fn on_region(&self, _start: u64, _end: u64, _kind: RegionKind) {}
    /// Per-worker byte progress when carving in parallel (`worker_id` is 0-based).
    fn on_worker_bytes(&self, _workers: usize, _worker_id: usize, _current: u64, _total: u64) {}
}
