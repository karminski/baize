//! Background disk layout build after scan (Web SSE incremental updates).

use crate::events::AgentEvent;
use crate::session::{AgentSession, DiskLayoutProgressState};
use baize_core::{DeletedFileInfo, DiskLayoutBuilder, DiskLayoutHints, DiskLayoutProgressSnapshot};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Mutex};

const DEFAULT_BATCH_SIZE: usize = 8_192;
const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(400);

fn batch_size() -> usize {
    std::env::var("BAIZE_DISK_LAYOUT_BATCH")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(DEFAULT_BATCH_SIZE)
}

pub async fn run_disk_layout_job(
    session: Arc<Mutex<AgentSession>>,
    events: broadcast::Sender<AgentEvent>,
) {
    let (job, files) = {
        let guard = session.lock().await;
        let scan = match guard.last_scan.as_ref() {
            Some(s) => s,
            None => return,
        };
        let probe = match guard.probe.as_ref() {
            Some(p) if p.total_bytes > 0 => p,
            _ => return,
        };
        let hints = guard
            .target_open_path
            .as_deref()
            .map(baize_core::disk_layout_hints_from_image)
            .unwrap_or_default();
        (
            LayoutJobParams {
                total_bytes: probe.total_bytes,
                hints,
                layer: scan.layer,
                files_total: scan.files.len(),
            },
            scan.files.clone(),
        )
    };

    let session_bg = Arc::clone(&session);
    let events_bg = events.clone();
    let result = tokio::task::spawn_blocking(move || {
        build_layout_batched(session_bg, events_bg, job, files)
    })
    .await;

    if let Err(e) = result {
        tracing::warn!(error = %e, "disk layout job join failed");
    }
}

struct LayoutJobParams {
    total_bytes: u64,
    hints: DiskLayoutHints,
    layer: u8,
    files_total: usize,
}

fn build_layout_batched(
    session: Arc<Mutex<AgentSession>>,
    events: broadcast::Sender<AgentEvent>,
    job: LayoutJobParams,
    files: Vec<DeletedFileInfo>,
) {
    let handle = match tokio::runtime::Handle::try_current() {
        Ok(h) => h,
        Err(_) => {
            tracing::warn!("disk layout job: no tokio runtime handle");
            return;
        }
    };

    let mut builder = DiskLayoutBuilder::new(job.total_bytes, &job.hints, job.layer);
    let batch_size = batch_size();
    let mut processed = 0usize;
    let mut last_emit = Instant::now();
    let mut force_emit = true;

    for batch in files.chunks(batch_size) {
        builder.paint_files_batch(batch);
        processed = processed.saturating_add(batch.len()).min(job.files_total);

        if force_emit
            || last_emit.elapsed() >= PROGRESS_MIN_INTERVAL
            || processed >= job.files_total
        {
            let snapshot = builder.snapshot_partial(processed, job.files_total);
            emit_progress(&handle, &session, &events, &snapshot);
            last_emit = Instant::now();
            force_emit = false;
        }
    }

    let final_layout = builder.finish();
    handle.block_on(async {
        let mut guard = session.lock().await;
        if let Some(scan) = guard.last_scan.as_mut() {
            scan.disk_layout = Some(final_layout);
        }
        guard.disk_layout_pending = false;
        guard.disk_layout_progress = None;
        let web_session = guard.for_web_transport();
        let _ = events.send(AgentEvent::DiskLayoutComplete {
            session: web_session.clone(),
        });
        let _ = events.send(AgentEvent::SessionUpdated { session: web_session });
    });
    tracing::info!(files_total = job.files_total, "disk layout build complete");
}

fn emit_progress(
    handle: &tokio::runtime::Handle,
    session: &Arc<Mutex<AgentSession>>,
    events: &broadcast::Sender<AgentEvent>,
    snapshot: &DiskLayoutProgressSnapshot,
) {
    handle.block_on(async {
        let mut guard = session.lock().await;
        if let Some(scan) = guard.last_scan.as_mut() {
            scan.disk_layout = Some(snapshot.layout.clone());
        }
        guard.disk_layout_progress = Some(DiskLayoutProgressState {
            files_processed: snapshot.files_processed,
            files_total: snapshot.files_total,
        });
        let _ = events.send(AgentEvent::DiskLayoutProgress {
            snapshot: snapshot.clone(),
        });
    });
}
