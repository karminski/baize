use baize_llm::LlmClient;
use serde::{Deserialize, Serialize};

/// User clues distilled into structured search constraints.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchProfile {
    pub description: String,
    pub doc_kinds: Vec<String>,
    pub must_contain: Vec<String>,
    pub should_contain: Vec<String>,
    pub extensions: Vec<String>,
    #[serde(default)]
    pub size_range: Option<(u64, u64)>,
    #[serde(default)]
    pub modified_after: Option<String>,
    /// Override per-file read cap for structured document probe (docx/xlsx/pdf), bytes.
    #[serde(default, alias = "office_probe_limit")]
    pub file_probe_limit: Option<usize>,
}

/// How a hit was supported (path keyword, byte match, optional LLM reason).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Evidence {
    PathKeyword { keyword: String },
    ByteMatch { needle: String, offset: u64 },
    OfficeTextMatch { needle: String, part: String },
    PdfTextMatch { needle: String, source: String },
    PdfEncrypted,
    LlmReason { reason: String },
}

/// A candidate file that matched feature search.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContentHit {
    pub mft_index: u64,
    #[serde(default)]
    pub disk_offset: Option<u64>,
    pub path: String,
    pub score: f64,
    pub evidence: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Options controlling probe IO and optional LLM stages.
#[derive(Clone)]
pub struct FeatureSearchOptions {
    pub max_candidates: usize,
    pub max_probe_files: usize,
    pub max_bytes_per_file: usize,
    pub max_bytes_per_probe_file: usize,
    pub max_llm_rank_candidates: usize,
    pub max_snippet_chars: usize,
    pub enable_llm_rank: bool,
    pub enable_llm_parse: bool,
    pub llm_client: Option<LlmClient>,
    /// Parallel workers for content probe (1 = sequential, default).
    pub probe_workers: usize,
}

pub const MAX_PROBE_WORKERS: usize = 16;

impl Default for FeatureSearchOptions {
    fn default() -> Self {
        Self {
            max_candidates: 50,
            max_probe_files: 30,
            max_bytes_per_file: 128 * 1024,
            max_bytes_per_probe_file: 2 * 1024 * 1024,
            max_llm_rank_candidates: 8,
            max_snippet_chars: 120,
            enable_llm_rank: true,
            enable_llm_parse: true,
            llm_client: None,
            probe_workers: 1,
        }
    }
}

impl FeatureSearchOptions {
    pub fn from_env() -> Self {
        let mut opts = Self::default();
        if std::env::var("BAIZE_FEATURE_LLM_RANK")
            .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
            .unwrap_or(false)
        {
            opts.enable_llm_rank = false;
        }
        if std::env::var("BAIZE_FEATURE_LLM_PARSE")
            .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
            .unwrap_or(false)
        {
            opts.enable_llm_parse = false;
        }
        if let Ok(v) = std::env::var("BAIZE_FEATURE_FILE_PROBE_MB")
            .or_else(|_| std::env::var("BAIZE_FEATURE_OFFICE_PROBE_MB"))
        {
            if let Ok(mb) = v.parse::<usize>() {
                opts.max_bytes_per_probe_file = mb.saturating_mul(1024 * 1024);
            }
        }
        if let Ok(v) = std::env::var("BAIZE_FEATURE_PROBE_WORKERS") {
            if let Ok(n) = v.parse::<usize>() {
                opts.probe_workers = n;
            }
        }
        opts
    }

    pub fn normalized_probe_workers(&self) -> usize {
        if self.probe_workers == 0 {
            1
        } else {
            self.probe_workers.min(MAX_PROBE_WORKERS)
        }
    }
}
