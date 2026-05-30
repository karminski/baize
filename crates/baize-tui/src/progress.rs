use crate::SectorMapView;
use baize_io::{LogScanProgress, RegionKind, ScanProgress};
use baize_io::{open_read_only, BlockDevice};
use console::Term;
use std::path::Path;

pub struct ProgressGuard {
    map: Option<SectorMapView>,
    log: LogScanProgress,
}

impl ProgressGuard {
    pub fn for_scan(label: &str, source_path: &Path, enabled: bool) -> Self {
        let map = if enabled && Term::stdout().is_term() {
            let Ok(device) = open_read_only(source_path) else {
                return Self::stderr_only(label);
            };
            let total = device.total_sectors() * device.sector_size();
            Some(SectorMapView::new(label, total))
        } else {
            None
        };
        let log = if map.is_some() {
            LogScanProgress::new(label)
        } else {
            LogScanProgress::with_stderr(label)
        };
        Self { map, log }
    }

    fn stderr_only(label: &str) -> Self {
        Self {
            map: None,
            log: LogScanProgress::with_stderr(label),
        }
    }

    pub fn as_progress(&self) -> Option<&dyn ScanProgress> {
        Some(self)
    }
}

impl ScanProgress for ProgressGuard {
    fn on_bytes(&self, current: u64, total: u64) {
        if let Some(map) = &self.map {
            map.on_bytes(current, total);
        }
        self.log.on_bytes(current, total);
    }

    fn on_region(&self, start: u64, end: u64, kind: RegionKind) {
        if let Some(map) = &self.map {
            map.on_region(start, end, kind);
        }
    }

    fn on_worker_bytes(&self, workers: usize, worker_id: usize, current: u64, total: u64) {
        if let Some(map) = &self.map {
            map.on_worker_bytes(workers, worker_id, current, total);
        }
        self.log.on_worker_bytes(workers, worker_id, current, total);
    }
}

impl Drop for ProgressGuard {
    fn drop(&mut self) {
        if let Some(p) = self.map.as_ref() {
            p.finish_and_clear();
        }
    }
}
