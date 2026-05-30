use crate::session::AgentPhase;
use baize_llm::ToolDefinition;
use serde_json::json;

pub struct PhaseToolRegistry {
    tools: Vec<ToolDefinition>,
    phase_map: Vec<(AgentPhase, Vec<&'static str>)>,
}

impl PhaseToolRegistry {
    pub fn new() -> Self {
        let tools = vec![
            ToolDefinition::new(
                "capture_intent",
                "Record what the user wants to recover (photos, documents, etc.)",
                json!({
                    "type": "object",
                    "properties": {
                        "intent": { "type": "string", "description": "User recovery intent in Chinese" }
                    },
                    "required": ["intent"]
                }),
            ),
            ToolDefinition::new(
                "capture_search_clues",
                "Parse user clues (contract, phone number, keywords) into a feature search profile",
                json!({
                    "type": "object",
                    "properties": {
                        "clues": { "type": "string", "description": "What the user remembers about the file" },
                        "file_probe_mb": { "type": "integer", "description": "Optional read limit in MB for Word/Excel/PDF content probe (default 2 when omitted). Alias: office_probe_mb." },
                        "office_probe_mb": { "type": "integer", "description": "Deprecated alias for file_probe_mb" }
                    },
                    "required": ["clues"]
                }),
            ),
            ToolDefinition::new(
                "search_by_features",
                "Search last scan by content/features (byte match + optional LLM rank); runs in background",
                json!({
                    "type": "object",
                    "properties": {
                        "clues": { "type": "string", "description": "Optional clues override" }
                    }
                }),
            ),
            ToolDefinition::new(
                "preview_candidate",
                "Preview a candidate file: extracts readable text from docx/xlsx (ZIP+XML) and PDF; plain text for others",
                json!({
                    "type": "object",
                    "properties": {
                        "mft_index": { "type": "integer", "description": "MFT index from search hits" }
                    },
                    "required": ["mft_index"]
                }),
            ),
            ToolDefinition::new(
                "recover_selected",
                "Recover only the given mft_index list from last scan",
                json!({
                    "type": "object",
                    "properties": {
                        "mft_ids": {
                            "type": "array",
                            "items": { "type": "integer" },
                            "description": "MFT indices to recover"
                        }
                    },
                    "required": ["mft_ids"]
                }),
            ),
            ToolDefinition::new(
                "list_volumes",
                "List available drive letters / volumes on this computer",
                json!({ "type": "object", "properties": {} }),
            ),
            ToolDefinition::new(
                "list_recent_images",
                "List disk image files (.img, .dd) found in Downloads/Documents",
                json!({ "type": "object", "properties": {} }),
            ),
            ToolDefinition::new(
                "set_target",
                "Set recovery target (e.g. H:) and automatically probe filesystem (NTFS, size, warnings)",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Drive letter or image path" }
                    },
                    "required": ["path"]
                }),
            ),
            ToolDefinition::new(
                "probe_target",
                "Check if target exists, is NTFS, and gather warnings",
                json!({ "type": "object", "properties": {} }),
            ),
            ToolDefinition::new(
                "present_scan_plan",
                "Describe the upcoming scan step to the user",
                json!({
                    "type": "object",
                    "properties": {
                        "summary": { "type": "string" }
                    },
                    "required": ["summary"]
                }),
            ),
            ToolDefinition::new(
                "get_scan_digest",
                "Get a short summary of the last scan results",
                json!({ "type": "object", "properties": {} }),
            ),
            ToolDefinition::new(
                "search_files",
                "Search last scan results by keyword in path or filename",
                json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string" }
                    },
                    "required": ["pattern"]
                }),
            ),
            ToolDefinition::new(
                "schedule_scan",
                "Start the planned scan on the confirmed target (host will run it)",
                json!({ "type": "object", "properties": {} }),
            ),
            ToolDefinition::new(
                "start_recover",
                "Recover all recoverable files from last scan to output folder",
                json!({
                    "type": "object",
                    "properties": {
                        "recover_all": { "type": "boolean", "default": true }
                    }
                }),
            ),
            ToolDefinition::new(
                "schedule_deeper_scan",
                "Move to next deeper scan layer when quick scan found nothing useful",
                json!({ "type": "object", "properties": {} }),
            ),
            ToolDefinition::new(
                "end_session",
                "End the recovery session",
                json!({ "type": "object", "properties": {} }),
            ),
        ];

        let phase_map = vec![
            (
                AgentPhase::Intent,
                vec![
                    "capture_intent",
                    "capture_search_clues",
                    "set_target",
                ],
            ),
            (
                AgentPhase::PickTarget,
                vec!["list_volumes", "list_recent_images", "set_target"],
            ),
            (AgentPhase::ProbeTarget, vec!["probe_target"]),
            (AgentPhase::PlanScan, vec!["present_scan_plan", "schedule_scan"]),
            (
                AgentPhase::Review,
                vec![
                    "get_scan_digest",
                    "search_files",
                    "capture_search_clues",
                    "search_by_features",
                    "schedule_deeper_scan",
                    "start_recover",
                    "recover_selected",
                ],
            ),
            (
                AgentPhase::FeatureSearch,
                vec![
                    "search_by_features",
                    "capture_search_clues",
                    "get_scan_digest",
                ],
            ),
            (
                AgentPhase::FeatureConfirm,
                vec![
                    "preview_candidate",
                    "recover_selected",
                    "search_by_features",
                    "capture_search_clues",
                    "schedule_deeper_scan",
                ],
            ),
            (
                AgentPhase::Decide,
                vec![
                    "start_recover",
                    "recover_selected",
                    "schedule_deeper_scan",
                    "end_session",
                    "get_scan_digest",
                ],
            ),
            (AgentPhase::Done, vec!["end_session"]),
        ];

        Self { tools, phase_map }
    }

    pub fn tools_for_phase(&self, phase: AgentPhase) -> Vec<ToolDefinition> {
        let names: Vec<&str> = self
            .phase_map
            .iter()
            .find(|(p, _)| *p == phase)
            .map(|(_, n)| n.clone())
            .unwrap_or_default();

        self.tools
            .iter()
            .filter(|t| names.iter().any(|n| t.function.name == *n))
            .cloned()
            .collect()
    }
}
