mod byte_match;
mod filter;
mod office_ooxml;
mod pdf_probe;
mod preview_extract;
mod probe;
mod probe_limits;
mod profile;
mod progress;
mod rank;
mod text_match;
mod types;

pub use profile::parse_profile;
pub use preview_extract::format_file_preview;
pub use progress::{FeatureSearchProgressReporter, FeatureSearchSnapshot};
pub use types::{
    ContentHit, Evidence, FeatureSearchOptions, SearchProfile,
};
use std::sync::Arc;
pub use filter::metadata_filter;
pub use probe::content_probe;
pub use rank::rank_hits;
pub use byte_match::{find_needles, path_keyword_hits};

use crate::types::ScanResult;
use crate::Result;
use std::path::Path;

/// Run metadata filter, content probe, and ranking for feature-guided recovery.
pub fn search_by_features(
    target: &Path,
    scan: &ScanResult,
    profile: SearchProfile,
    opts: FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<ContentHit>> {
    if let Some(p) = &progress {
        p.on_filter_start(scan.files.len());
    }
    let candidates = metadata_filter(scan, &profile, opts.max_candidates);
    let to_probe = candidates.len().min(opts.max_probe_files);
    if let Some(p) = &progress {
        p.on_filter_done(candidates.len(), to_probe);
    }
    let mut hits = content_probe(target, scan, &candidates, &profile, &opts, progress.clone())?;
    if hits.is_empty() && !candidates.is_empty() && profile.must_contain.is_empty() {
        hits = candidates
            .iter()
            .take(10)
            .map(|f| ContentHit {
                mft_index: f.mft_index,
                disk_offset: f.disk_offset,
                path: f.path.clone(),
                score: 0.0,
                evidence: byte_match::path_keyword_hits(
                    &f.path,
                    &profile.doc_kinds,
                ),
                snippet: None,
            })
            .filter(|h| !h.evidence.is_empty())
            .collect();
    }
    if let Some(p) = &progress {
        p.on_ranking(hits.len());
    }
    rank_hits(hits, scan, &profile, &opts)
}
