use crate::session::AgentSession;
use baize_tui::SectorMapSnapshot;
use baize_core::{DiskLayoutProgressSnapshot, FeatureSearchSnapshot};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct LlmLogEntry {
    pub id: String,
    pub at_ms: u64,
    pub round: u8,
    pub ok: bool,
    pub request: Value,
    pub response: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    SessionUpdated {
        session: AgentSession,
    },
    ScanProgress {
        snapshot: SectorMapSnapshot,
    },
    ScanComplete {
        recoverable_count: usize,
        layer: u8,
        /// Merged session snapshot (no scan file list) for Web UI refresh.
        session: AgentSession,
    },
    DiskLayoutProgress {
        snapshot: DiskLayoutProgressSnapshot,
    },
    DiskLayoutComplete {
        session: AgentSession,
    },
    RecoverProgress {
        snapshot: SectorMapSnapshot,
    },
    RecoverComplete {
        recovered_count: usize,
        output_dir: String,
    },
    FeatureSearchProgress {
        snapshot: FeatureSearchSnapshot,
    },
    FeatureSearchComplete {
        hit_count: usize,
    },
    Error {
        message: String,
    },
    LlmLog {
        entry: LlmLogEntry,
    },
}
