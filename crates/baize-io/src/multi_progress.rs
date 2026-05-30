use crate::{RegionKind, ScanProgress};

/// Fan-out scan progress to multiple sinks (e.g. sector map + log).
pub struct MultiScanProgress<'a> {
    parts: Vec<&'a dyn ScanProgress>,
}

impl<'a> MultiScanProgress<'a> {
    pub fn new(parts: Vec<&'a dyn ScanProgress>) -> Self {
        Self { parts }
    }
}

impl ScanProgress for MultiScanProgress<'_> {
    fn on_bytes(&self, current: u64, total: u64) {
        for part in &self.parts {
            part.on_bytes(current, total);
        }
    }

    fn on_region(&self, start: u64, end: u64, kind: RegionKind) {
        for part in &self.parts {
            part.on_region(start, end, kind);
        }
    }

    fn on_worker_bytes(&self, workers: usize, worker_id: usize, current: u64, total: u64) {
        for part in &self.parts {
            part.on_worker_bytes(workers, worker_id, current, total);
        }
    }
}
