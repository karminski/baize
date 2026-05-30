mod display;
mod handlers;
mod normalize;
mod registry;

pub use display::{tool_args_preview, tool_display_name, tool_result_hint};
pub use handlers::{
    after_scan_complete, execute_tool, run_recover_blocking, run_recover_job, run_scan_blocking,
    after_feature_search_complete, format_feature_hits_summary, run_feature_search_job,
    run_scan_job, FeatureSearchJob,
    RecoverJob, ScanJob, ToolAction,
};
pub use normalize::{is_set_target_tool, tool_failure_hint};
pub use registry::PhaseToolRegistry;
