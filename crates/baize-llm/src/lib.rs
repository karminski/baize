mod agent_chat;
mod client;
mod search_profile;
mod search_rank;
mod config;
mod error;
mod extraction;
mod naming;
mod path_assist;
mod pipeline;
mod reassembly;
mod repair;
mod repairers;
mod scoring;
mod triage_assist;
mod triage_policy;
mod type_correction;

pub use agent_chat::{
    block_on_chat_with_tools, AssistantMessage, ChatCompletion, ChatMessage, FunctionCall,
    ToolCall, ToolDefinition,
};
pub use client::{block_on_chat, is_retriable_status, LlmClient};
pub use config::{mask_secret, EnvLoadReport, LlmConfig, ReasoningEffortMode, ThinkingMode};
pub use error::{LlmError, Result};
pub use extraction::{write_extraction_report, DebrisSample};
pub use naming::{content_sample, suggest_name, NamingInput, NamingOutput};
pub use path_assist::{suggest_layer2_path, PathAssistInput, PathAssistOutput};
pub use pipeline::{LlmPipeline, PipelineOptions, PipelineResult, RecoveredBlob};
pub use reassembly::{reassemble_text_fragments, FragmentBlock, ReassemblyOutput};
pub use repair::{repair_file, RepairInput, RepairOutput};
pub use repairers::{
    repair_json_fragment, repair_markup_fragment, repair_pdf_trailer, repair_rtf_fragment,
    repair_sqlite_pages, repair_zip_central_directory, RepairArtifact,
};
pub use scoring::{review_blob_quality, should_review_with_llm, LlmQualityReview};
pub use search_profile::{parse_search_profile, SearchProfileJson};
pub use search_rank::{rank_feature_hits_batch, FeatureHitCard, FeatureRankEntry};
pub use triage_assist::{assist_triage_scenario, TriageAssistOutput, TriageSignalsInput};
pub use triage_policy::{
    should_extract_with_llm, should_name_with_llm, should_repair_with_llm,
    should_type_correct_with_llm, TriageLlmPolicy,
};
pub use type_correction::{
    correct_file_type, deterministic_type_correction, strip_duplicate_extension,
    TypeCorrectionInput, TypeCorrectionOutput,
};
