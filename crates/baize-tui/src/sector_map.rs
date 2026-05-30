use baize_io::{RegionKind, ScanProgress};
use console::style;
use serde::Serialize;
use indicatif::{HumanBytes, HumanDuration};
use owo_colors::OwoColorize;
use std::io::{self, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAP_COLS: usize = 36;
pub const MAP_ROWS: usize = 4;
pub const MAP_CELL_COUNT: usize = MAP_COLS * MAP_ROWS;
const CELL_COUNT: usize = MAP_CELL_COUNT;

/// Serializable sector-map state for Web SSE progress.
#[derive(Debug, Clone, Serialize)]
pub struct SectorMapSnapshot {
    pub label: String,
    pub total_bytes: u64,
    pub bytes_done: u64,
    /// Cell states: 0=pending, 1=scanned, 2=indexed, 3=system
    pub cells: Vec<u8>,
    pub workers: Vec<(u64, u64)>,
    /// Wall time since this scan progress view was created.
    pub elapsed_ms: u64,
    /// Estimated remaining time from current throughput; omitted when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta_ms: Option<u64>,
}

impl SectorMapSnapshot {
    /// Plain-text lines for embedding in a ratatui panel (no ANSI in map rows).
    pub fn render_lines_plain(&self) -> Vec<String> {
        let total_bytes = self.total_bytes.max(1);
        let bytes = self.bytes_done.min(total_bytes);
        let pct = (bytes as f64 / total_bytes as f64 * 100.0).min(100.0);

        let mut lines = Vec::new();
        lines.push(format!(
            "{}  {} / {} ({:.1}%)  已用 {}  剩余 {}",
            self.label,
            HumanBytes(bytes),
            HumanBytes(total_bytes),
            pct,
            format_duration_ms(self.elapsed_ms),
            self.eta_ms
                .map(|ms| format_duration_ms(ms))
                .unwrap_or_else(|| "—".into())
        ));

        for row in 0..MAP_ROWS {
            let mut row_str = String::with_capacity(MAP_COLS);
            for col in 0..MAP_COLS {
                let idx = row * MAP_COLS + col;
                let ch = match self.cells.get(idx).copied().unwrap_or(0) {
                    1 => '█',
                    2 | 3 => '▓',
                    _ => '░',
                };
                row_str.push(ch);
            }
            lines.push(row_str);
        }

        lines.push("Legend: pending scanned system".into());

        if self.workers.len() > 1 {
            let mut worker_line = format!("Workers ({}): ", self.workers.len());
            for (id, (cur, tot)) in self.workers.iter().enumerate() {
                let w_pct = if *tot > 0 {
                    (*cur as f64 / *tot as f64 * 100.0) as u32
                } else {
                    0
                };
                let filled = (w_pct as usize).min(8);
                let bar: String = (0..8)
                    .map(|i| if i < filled { '█' } else { '░' })
                    .collect();
                worker_line.push_str(&format!(" W{id}[{bar}]{w_pct}%"));
            }
            lines.push(worker_line);
        }

        lines
    }
}

fn format_duration_ms(ms: u64) -> String {
    let secs = (ms / 1000).max(0);
    if secs < 60 {
        return format!("{secs}s");
    }
    let mins = secs / 60;
    let rem = secs % 60;
    if mins < 60 {
        return if rem > 0 {
            format!("{mins}m{rem}s")
        } else {
            format!("{mins}m")
        };
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if rem_mins > 0 {
        format!("{hours}h{rem_mins}m")
    } else {
        format!("{hours}h")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellState {
    Pending = 0,
    Scanned = 1,
    Indexed = 2,
    System = 3,
}

impl CellState {
    fn from_region(kind: RegionKind) -> Self {
        match kind {
            RegionKind::Scanned => CellState::Scanned,
            RegionKind::Indexed => CellState::Indexed,
            RegionKind::System => CellState::System,
        }
    }

    fn merge(self, other: Self) -> Self {
        if other as u8 > self as u8 {
            other
        } else {
            self
        }
    }
}

/// Defrag-style sector map with byte progress and optional per-worker bars.
pub struct SectorMapView {
    label: String,
    total_bytes: u64,
    cells: Mutex<Vec<CellState>>,
    bytes_done: Mutex<u64>,
    workers: Mutex<Vec<(u64, u64)>>,
    lines_drawn: Mutex<usize>,
    last_draw: Mutex<Instant>,
    started: Instant,
    /// When true, redraw writes to stdout (CLI). When false, only updates internal state for `render_lines`.
    stdout_mode: bool,
}

impl SectorMapView {
    pub fn new(label: impl Into<String>, total_bytes: u64) -> Self {
        Self::with_stdout_mode(label, total_bytes, true)
    }

    /// Embedded TUI mode: no stdout redraw; call `render_lines` from ratatui.
    pub fn for_embedded(label: impl Into<String>, total_bytes: u64) -> Self {
        Self::with_stdout_mode(label, total_bytes, false)
    }

    fn with_stdout_mode(label: impl Into<String>, total_bytes: u64, stdout_mode: bool) -> Self {
        Self {
            label: label.into(),
            total_bytes: total_bytes.max(1),
            cells: Mutex::new(vec![CellState::Pending; CELL_COUNT]),
            bytes_done: Mutex::new(0),
            workers: Mutex::new(Vec::new()),
            lines_drawn: Mutex::new(0),
            // Do not subtract from Instant::now() — can panic on Windows (underflow).
            last_draw: Mutex::new(Instant::now()),
            started: Instant::now(),
            stdout_mode,
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn bytes_done(&self) -> u64 {
        *self.bytes_done.lock().unwrap()
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub fn snapshot(&self) -> SectorMapSnapshot {
        let cells = self.cells.lock().unwrap();
        let bytes = self.resolved_bytes_done();
        let workers = self.workers.lock().unwrap().clone();
        let (elapsed_ms, eta_ms) = self.timing_fields(bytes);
        SectorMapSnapshot {
            label: self.label.clone(),
            total_bytes: self.total_bytes,
            bytes_done: bytes,
            cells: cells.iter().map(|c| *c as u8).collect(),
            workers,
            elapsed_ms,
            eta_ms,
        }
    }

    fn timing_fields(&self, bytes_done: u64) -> (u64, Option<u64>) {
        let elapsed = self.started.elapsed();
        let elapsed_ms = elapsed.as_millis() as u64;
        let eta_ms = if bytes_done > 0 && bytes_done < self.total_bytes {
            Some(
                (elapsed.as_secs_f64() / bytes_done as f64
                    * (self.total_bytes - bytes_done) as f64
                    * 1000.0) as u64,
            )
        } else {
            None
        };
        (elapsed_ms, eta_ms)
    }

    fn resolved_bytes_done(&self) -> u64 {
        let workers = self.workers.lock().unwrap();
        if !workers.is_empty() {
            return workers
                .iter()
                .map(|(current, _)| *current)
                .sum::<u64>()
                .min(self.total_bytes);
        }
        (*self.bytes_done.lock().unwrap()).min(self.total_bytes)
    }

    fn byte_to_cell(&self, byte: u64) -> usize {
        ((byte as u128 * CELL_COUNT as u128) / self.total_bytes as u128) as usize
    }

    fn paint_region(&self, start: u64, end: u64, kind: RegionKind) {
        if end <= start {
            return;
        }
        let state = CellState::from_region(kind);
        let start_cell = self.byte_to_cell(start).min(CELL_COUNT - 1);
        let end_cell = self.byte_to_cell(end.saturating_sub(1)).min(CELL_COUNT - 1);
        let mut cells = self.cells.lock().unwrap();
        for idx in start_cell..=end_cell {
            cells[idx] = cells[idx].merge(state);
        }
    }

    fn maybe_redraw(&self) {
        let mut last = self.last_draw.lock().unwrap();
        if last.elapsed() < Duration::from_millis(80) {
            return;
        }
        *last = Instant::now();
        drop(last);
        if self.stdout_mode {
            self.redraw_stdout();
        }
    }

    /// Plain-text lines for embedding in a ratatui panel (no ANSI in map rows for width stability).
    pub fn render_lines_plain(&self) -> Vec<String> {
        let cells = self.cells.lock().unwrap();
        let bytes = self.resolved_bytes_done();
        let workers = self.workers.lock().unwrap();
        let pct = (bytes as f64 / self.total_bytes as f64 * 100.0).min(100.0);
        let elapsed = self.started.elapsed();
        let eta_secs = if bytes > 0 && bytes < self.total_bytes {
            elapsed.as_secs_f64() / bytes as f64 * (self.total_bytes - bytes) as f64
        } else {
            0.0
        };

        let mut lines = Vec::new();
        lines.push(format!(
            "{}  {} / {} ({:.1}%)  ETA {:.0}s",
            self.label,
            HumanBytes(bytes),
            HumanBytes(self.total_bytes),
            pct,
            eta_secs
        ));

        for row in 0..MAP_ROWS {
            let mut row_str = String::with_capacity(MAP_COLS);
            for col in 0..MAP_COLS {
                let ch = match cells[row * MAP_COLS + col] {
                    CellState::Pending => '░',
                    CellState::Scanned => '█',
                    CellState::Indexed | CellState::System => '▓',
                };
                row_str.push(ch);
            }
            lines.push(row_str);
        }

        lines.push("Legend: pending scanned system".into());

        if workers.len() > 1 {
            let mut worker_line = format!("Workers ({}): ", workers.len());
            for (id, (cur, tot)) in workers.iter().enumerate() {
                let w_pct = if *tot > 0 {
                    (*cur as f64 / *tot as f64 * 100.0) as u32
                } else {
                    0
                };
                let filled = (w_pct as usize).min(8);
                let bar: String = (0..8)
                    .map(|i| if i < filled { '█' } else { '░' })
                    .collect();
                worker_line.push_str(&format!(" W{id}[{bar}]{w_pct}%"));
            }
            lines.push(worker_line);
        }

        lines
    }

    fn redraw_stdout(&self) {
        let cells = self.cells.lock().unwrap();
        let bytes = self.resolved_bytes_done();
        let workers = self.workers.lock().unwrap();
        let pct = (bytes as f64 / self.total_bytes as f64 * 100.0).min(100.0);
        let elapsed = self.started.elapsed();
        let eta = if bytes > 0 && bytes < self.total_bytes {
            let secs =
                elapsed.as_secs_f64() / bytes as f64 * (self.total_bytes - bytes) as f64;
            HumanDuration(Duration::from_secs_f64(secs))
        } else {
            HumanDuration(Duration::ZERO)
        };

        let mut lines: Vec<String> = Vec::new();
        lines.push(format!(
            "{}  {} / {} ({:.1}%)  ETA {}",
            self.label,
            HumanBytes(bytes),
            HumanBytes(self.total_bytes),
            pct,
            eta
        ));

        for row in 0..MAP_ROWS {
            let mut row_str = String::new();
            for col in 0..MAP_COLS {
                let ch = match cells[row * MAP_COLS + col] {
                    CellState::Pending => '░',
                    CellState::Scanned => '█',
                    CellState::Indexed => '▓',
                    CellState::System => '▓',
                };
                let styled = match cells[row * MAP_COLS + col] {
                    CellState::Pending => ch.to_string().bright_black().to_string(),
                    CellState::Scanned => ch.to_string().green().to_string(),
                    CellState::Indexed | CellState::System => ch.to_string().magenta().to_string(),
                };
                row_str.push_str(&styled);
            }
            lines.push(row_str);
        }

        lines.push(
            "Legend: ".to_string()
                + &style("░").bright_black().to_string()
                + " pending  "
                + &style("█").green().to_string()
                + " scanned  "
                + &style("▓").magenta().to_string()
                + " system/index",
        );

        if workers.len() > 1 {
            let mut worker_line = format!("Workers ({}): ", workers.len());
            for (id, (cur, tot)) in workers.iter().enumerate() {
                let w_pct = if *tot > 0 {
                    (*cur as f64 / *tot as f64 * 100.0) as u32
                } else {
                    0
                };
                let filled = (w_pct as usize).min(8);
                let bar: String = (0..8)
                    .map(|i| if i < filled { '█' } else { '░' })
                    .collect();
                worker_line.push_str(&format!(" W{id}[{bar}]{w_pct}%"));
            }
            lines.push(worker_line);
        }

        let mut stdout = io::stdout();
        let prev = *self.lines_drawn.lock().unwrap();
        if prev > 0 {
            let _ = write!(stdout, "\x1b[{prev}A");
            for _ in 0..prev {
                let _ = write!(stdout, "\x1b[2K\r");
            }
        }
        for line in &lines {
            let _ = writeln!(stdout, "{line}");
        }
        let _ = stdout.flush();
        *self.lines_drawn.lock().unwrap() = lines.len();
    }

    pub fn finish_and_clear(&self) {
        if !self.stdout_mode {
            return;
        }
        let n = *self.lines_drawn.lock().unwrap();
        if n > 0 {
            let mut stdout = io::stdout();
            let _ = write!(stdout, "\x1b[{n}A");
            for _ in 0..n {
                let _ = write!(stdout, "\x1b[2K\r");
            }
            let _ = stdout.flush();
            *self.lines_drawn.lock().unwrap() = 0;
        }
    }
}

impl ScanProgress for SectorMapView {
    fn on_bytes(&self, current: u64, total: u64) {
        let _ = total;
        *self.bytes_done.lock().unwrap() = current.min(self.total_bytes);
        self.maybe_redraw();
    }

    fn on_region(&self, start: u64, end: u64, kind: RegionKind) {
        self.paint_region(start, end, kind);
        // Layer 2 carve reports progress via on_region; keep bytes_done in sync for Web bars.
        if matches!(kind, RegionKind::Scanned) && end > start && self.workers.lock().unwrap().is_empty()
        {
            let mut done = self.bytes_done.lock().unwrap();
            *done = (*done).max(end.min(self.total_bytes));
        }
        self.maybe_redraw();
    }

    fn on_worker_bytes(&self, workers: usize, worker_id: usize, current: u64, total: u64) {
        let mut w = self.workers.lock().unwrap();
        if w.len() != workers {
            w.resize(workers, (0, 0));
        }
        if worker_id < w.len() {
            w[worker_id] = (current, total);
        }
        drop(w);
        let sum = self
            .workers
            .lock()
            .unwrap()
            .iter()
            .map(|(c, _)| *c)
            .sum::<u64>()
            .min(self.total_bytes);
        *self.bytes_done.lock().unwrap() = sum;
        self.maybe_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanned_regions_update_byte_progress_for_layer2_style_carve() {
        let map = SectorMapView::for_embedded("Layer 2", 10_000);
        map.on_region(0, 2_500, RegionKind::Scanned);
        assert_eq!(map.snapshot().bytes_done, 2_500);
        map.on_region(2_500, 6_000, RegionKind::Scanned);
        assert_eq!(map.snapshot().bytes_done, 6_000);
    }

    #[test]
    fn worker_bytes_aggregate_into_snapshot() {
        let map = SectorMapView::for_embedded("Layer 2", 10_000);
        map.on_worker_bytes(2, 0, 2_000, 5_000);
        map.on_worker_bytes(2, 1, 1_500, 5_000);
        assert_eq!(map.snapshot().bytes_done, 3_500);
    }
}
