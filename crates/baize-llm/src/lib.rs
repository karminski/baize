mod client;
mod config;
mod error;
mod extraction;
mod naming;
mod pipeline;
mod reassembly;
mod repair;
mod scoring;
mod type_correction;

pub use client::{block_on_chat, is_retriable_status, LlmClient};
pub use config::{LlmConfig, ReasoningEffortMode, ThinkingMode};
pub use error::{LlmError, Result};
pub use extraction::{write_extraction_report, DebrisSample};
pub use naming::{content_sample, suggest_name, NamingInput, NamingOutput};
pub use pipeline::{LlmPipeline, PipelineOptions, PipelineResult, RecoveredBlob};
pub use reassembly::{reassemble_text_fragments, FragmentBlock, ReassemblyOutput};
pub use repair::{repair_file, RepairInput, RepairOutput};
pub use scoring::{review_blob_quality, should_review_with_llm, LlmQualityReview};
pub use type_correction::{
    correct_file_type, deterministic_type_correction, strip_duplicate_extension,
    TypeCorrectionInput, TypeCorrectionOutput,
};
