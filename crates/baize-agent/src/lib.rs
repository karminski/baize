mod activity;
mod disk_layout_job;
mod digest;
mod error;
mod events;
mod fsm;
mod llm_log;
mod r#loop;
mod prompts;
mod service;
mod session;
mod tools;
pub mod tui;

pub use digest::{
    build_scan_digest, filter_candidates, filter_candidates_with_limit, scan_digest_json,
    ScanDigest, SampleFile, DEFAULT_FILE_LIST_LIMIT, MAX_FILE_SEARCH_LIMIT,
};
pub use error::{AgentError, Result};
pub use events::{AgentEvent, LlmLogEntry};
pub use r#loop::AgentLoop;
pub use service::AgentService;
pub use session::{AgentPhase, AgentSession, ChatLine, ConfirmPrompt, IntentMode};
pub use tools::{execute_tool, PhaseToolRegistry, ToolAction};
pub use tui::run_agent_tui;
