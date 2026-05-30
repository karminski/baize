use crate::ScanProgress;
use std::io::Write;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Logs scan byte progress to `tracing` and optionally stderr (CLI).
#[derive(Debug)]
pub struct LogScanProgress {
    label: String,
    stderr: bool,
    state: Mutex<LogState>,
    min_interval: Duration,
    min_step_pct: u8,
}

#[derive(Debug)]
struct LogState {
    last_pct: u8,
    last_at: Instant,
}

impl LogScanProgress {
    pub fn new(label: impl Into<String>) -> Self {
        Self::with_options(label, false)
    }

    /// Also print human-readable lines to stderr (for `baize scan` without TUI).
    pub fn with_stderr(label: impl Into<String>) -> Self {
        Self::with_options(label, true)
    }

    fn with_options(label: impl Into<String>, stderr: bool) -> Self {
        Self {
            label: label.into(),
            stderr,
            state: Mutex::new(LogState {
                last_pct: 255,
                // First on_bytes(0, _) still emits via pct == 0 in should_emit.
                last_at: Instant::now(),
            }),
            min_interval: Duration::from_secs(5),
            min_step_pct: 1,
        }
    }

    fn should_emit(&self, pct: u8) -> bool {
        let mut st = self.state.lock().expect("log progress lock");
        let now = Instant::now();
        let pct_step = pct.saturating_sub(st.last_pct) >= self.min_step_pct || pct == 100;
        let time_step = now.duration_since(st.last_at) >= self.min_interval;
        if pct == 0 || pct_step || time_step {
            st.last_pct = pct;
            st.last_at = now;
            true
        } else {
            false
        }
    }

    fn emit_bytes(&self, current: u64, total: u64) {
        let pct = if total > 0 {
            ((current.saturating_mul(100)) / total).min(100) as u8
        } else {
            0
        };
        if !self.should_emit(pct) {
            return;
        }
        tracing::info!(
            task = %self.label,
            bytes_done = current,
            total_bytes = total,
            pct,
            "scan progress"
        );
        if self.stderr {
            let _ = writeln!(
                std::io::stderr(),
                "[{}] {} / {} ({pct}%)",
                self.label,
                format_bytes(current),
                format_bytes(total),
            );
        }
    }
}

impl ScanProgress for LogScanProgress {
    fn on_bytes(&self, current: u64, total: u64) {
        self.emit_bytes(current, total);
    }

    fn on_worker_bytes(&self, workers: usize, worker_id: usize, current: u64, total: u64) {
        let pct = if total > 0 {
            ((current.saturating_mul(100)) / total).min(100) as u8
        } else {
            0
        };
        tracing::debug!(
            task = %self.label,
            workers,
            worker_id,
            bytes_done = current,
            worker_total = total,
            pct,
            "scan worker progress"
        );
        // Keep aggregate bar moving for multi-worker carves.
        if worker_id == 0 {
            self.emit_bytes(current, total.max(1));
        }
    }
}

fn format_bytes(n: u64) -> String {
    const GB: u64 = 1024 * 1024 * 1024;
    const MB: u64 = 1024 * 1024;
    const KB: u64 = 1024;
    if n >= GB {
        format!("{:.1} GB", n as f64 / GB as f64)
    } else if n >= MB {
        format!("{:.1} MB", n as f64 / MB as f64)
    } else if n >= KB {
        format!("{:.1} KB", n as f64 / KB as f64)
    } else {
        format!("{n} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_progress_emits_first_and_hundred_percent() {
        let log = LogScanProgress::new("test");
        log.on_bytes(0, 1000);
        log.on_bytes(500, 1000);
        log.on_bytes(1000, 1000);
    }
}
