mod dedupe;
mod disk_layout;
mod file_kind;
mod error;
mod feature_search;
mod layer;
mod layer2;
mod layer3;
mod progress;
mod recover;
mod recovery_manifest;
mod scan;
mod source;
mod triage;
mod types;

pub use dedupe::{apply_dedupe, merge_recover_results};
pub use disk_layout::{
    bootstrap_disk_layout, build_disk_layout, disk_layout_hints_from_image, DiskLayoutBuilder,
    DiskLayoutHints, DiskLayoutLegendItem, DiskLayoutProgressSnapshot, DiskLayoutSnapshot,
    CELL_FILE_CODE, DISK_STRIP_CELLS,
};
pub use file_kind::{classify_cell_kind, extension_from_path};
pub use error::{CoreError, Result};
pub use feature_search::{
    content_probe, find_needles, format_file_preview, metadata_filter, parse_profile,
    path_keyword_hits, rank_hits, search_by_features, ContentHit, Evidence,
    FeatureSearchOptions, FeatureSearchProgressReporter, FeatureSearchSnapshot, SearchProfile,
};
pub use layer::{recover_auto, recover_with_layer, scan_auto, scan_with_layer};
pub use layer2::{
    recover_carved_files, recover_carved_files_with_options, scan_carved_files,
    scan_carved_files_with_options,
};
pub use layer3::{recover_carved_blobs, scan_carved_blobs};
pub use progress::{ByteProgress, RegionKind, ScanProgress};
pub use recover::recover_files;
pub use recovery_manifest::{
    list_recovery_history, list_recovery_history_with_limits, now_ms, read_recovery_manifest,
    write_recovery_manifest, RecoveryFileSummary, RecoveryManifest, RecoverySessionSummary,
    DEFAULT_MAX_FILES_PER_SESSION, DEFAULT_MAX_SESSIONS, MANIFEST_FILENAME,
};
pub use scan::scan_deleted_files;
pub use source::{ensure_source_accessible, parse_device_source, RecoverySource};
pub use triage::{
    attach_scan_triage, build_triage_plan, classify_scenario, layers_to_try, probe_image,
    TriagePlan,
};
pub use types::{
    CarveStats, DedupeSummary, DeletedFileInfo, LlmRecoverOptions, RecoverResult, RecoveredFile,
    RecoveryLayer, ScanResult, TriageConfidence, TriageOptions, TriageScenario, TriageSignals,
    TriageSummary, DEFAULT_TRIAGE_LARGE_FILE_BYTES,
};
