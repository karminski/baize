use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Live feature-search progress for Web SSE / CLI logs.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FeatureSearchSnapshot {
    pub phase: String,
    pub phase_label: String,
    pub total_in_scan: usize,
    pub filtered_candidates: usize,
    pub files_to_probe: usize,
    pub files_probed: usize,
    pub match_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_path: Option<String>,
    pub read_limit_bytes: u64,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta_ms: Option<u64>,
}

struct Inner {
    phase: String,
    phase_label: String,
    total_in_scan: usize,
    filtered_candidates: usize,
    files_to_probe: usize,
    files_probed: usize,
    match_count: usize,
    current_path: Option<String>,
}

pub type FeatureSearchProgressCallback = Arc<dyn Fn(FeatureSearchSnapshot) + Send + Sync>;

/// Reports feature-search phases: filter → content probe → rank.
pub struct FeatureSearchProgressReporter {
    started: Instant,
    read_limit_bytes: u64,
    state: Mutex<Inner>,
    on_update: Option<FeatureSearchProgressCallback>,
}

impl FeatureSearchProgressReporter {
    pub fn with_update_hook(
        read_limit_bytes: usize,
        on_update: Option<FeatureSearchProgressCallback>,
    ) -> Arc<Self> {
        Arc::new(Self {
            started: Instant::now(),
            read_limit_bytes: read_limit_bytes as u64,
            state: Mutex::new(Inner {
                phase: "filtering".into(),
                phase_label: "筛选候选文件".into(),
                total_in_scan: 0,
                filtered_candidates: 0,
                files_to_probe: 0,
                files_probed: 0,
                match_count: 0,
                current_path: None,
            }),
            on_update,
        })
    }

    pub fn snapshot(&self) -> FeatureSearchSnapshot {
        let inner = self.state.lock().expect("feature progress lock");
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let eta_ms = if inner.files_probed > 0 && inner.files_probed < inner.files_to_probe {
            Some(
                (elapsed_ms as f64 / inner.files_probed as f64
                    * (inner.files_to_probe - inner.files_probed) as f64) as u64,
            )
        } else {
            None
        };
        FeatureSearchSnapshot {
            phase: inner.phase.clone(),
            phase_label: inner.phase_label.clone(),
            total_in_scan: inner.total_in_scan,
            filtered_candidates: inner.filtered_candidates,
            files_to_probe: inner.files_to_probe,
            files_probed: inner.files_probed,
            match_count: inner.match_count,
            current_path: inner.current_path.clone(),
            read_limit_bytes: self.read_limit_bytes,
            elapsed_ms,
            eta_ms,
        }
    }

    fn fire(&self) {
        if let Some(cb) = &self.on_update {
            cb(self.snapshot());
        }
    }

    pub fn on_filter_start(&self, total_in_scan: usize) {
        {
            let mut s = self.state.lock().expect("feature progress lock");
            s.phase = "filtering".into();
            s.phase_label = "筛选候选文件".into();
            s.total_in_scan = total_in_scan;
            s.filtered_candidates = 0;
            s.files_to_probe = 0;
            s.files_probed = 0;
            s.match_count = 0;
            s.current_path = None;
        }
        self.fire();
    }

    pub fn on_filter_done(&self, filtered: usize, to_probe: usize) {
        {
            let mut s = self.state.lock().expect("feature progress lock");
            s.filtered_candidates = filtered;
            s.files_to_probe = to_probe;
        }
        self.fire();
    }

    pub fn on_probe_start(&self) {
        {
            let mut s = self.state.lock().expect("feature progress lock");
            s.phase = "probing".into();
            s.phase_label = "读取并匹配文件内容".into();
            s.files_probed = 0;
            s.match_count = 0;
            s.current_path = None;
        }
        self.fire();
    }

    pub fn on_probe_file(&self, path: &str, matched: bool) {
        {
            let mut s = self.state.lock().expect("feature progress lock");
            s.files_probed += 1;
            if matched {
                s.match_count += 1;
            }
            s.current_path = Some(truncate_path(path));
        }
        self.fire();
    }

    pub fn on_ranking(&self, preliminary_hits: usize) {
        {
            let mut s = self.state.lock().expect("feature progress lock");
            s.phase = "ranking".into();
            s.phase_label = "排序与精选结果".into();
            s.match_count = preliminary_hits;
            s.current_path = None;
        }
        self.fire();
    }
}

fn truncate_path(path: &str) -> String {
    const MAX: usize = 72;
    if path.chars().count() <= MAX {
        return path.to_string();
    }
    let tail: String = path.chars().rev().take(MAX - 1).collect();
    format!("…{}", tail.chars().rev().collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reporter_tracks_probe_progress() {
        let reporter = FeatureSearchProgressReporter::with_update_hook(2 * 1024 * 1024, None);
        reporter.on_filter_start(1000);
        reporter.on_filter_done(50, 30);
        reporter.on_probe_start();
        reporter.on_probe_file("\\docs\\invoice.pdf", true);
        let snap = reporter.snapshot();
        assert_eq!(snap.files_probed, 1);
        assert_eq!(snap.match_count, 1);
        assert_eq!(snap.phase, "probing");
    }
}
