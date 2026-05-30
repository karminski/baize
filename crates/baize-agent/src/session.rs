use baize_core::{ContentHit, RecoveryLayer, ScanResult, SearchProfile};
use baize_io::ProbeResult;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    Welcome,
    Intent,
    PickTarget,
    ProbeTarget,
    ConfirmRisk,
    PlanScan,
    Scanning,
    Review,
    FeatureSearch,
    FeatureConfirm,
    Decide,
    Recovering,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentMode {
    Filename,
    FeatureSearch,
    FullRecover,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSession {
    pub phase: AgentPhase,
    pub intent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_mode: Option<IntentMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_profile: Option<SearchProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_hits: Option<Vec<ContentHit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_mft_ids: Option<Vec<u64>>,
    pub target_open_path: Option<String>,
    pub target_display: Option<String>,
    pub probe: Option<ProbeResult>,
    pub risk_confirmed: bool,
    pub current_layer: u8,
    pub last_scan: Option<ScanResult>,
    pub output_dir: String,
    pub carve_threads: usize,
    /// When set, overrides `BAIZE_FEATURE_PROBE_WORKERS` for feature content probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_workers: Option<usize>,
    pub messages: Vec<ChatLine>,
    pub pending_confirm: Option<ConfirmPrompt>,
    /// True while LLM, tools, scan, recover, or feature search is running.
    #[serde(default)]
    pub busy: bool,
    /// Short human-readable activity for Web/TUI (e.g. "正在思考…").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_line: Option<String>,
    /// Completed scan per layer in this session (survives deepen_scan).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scan_layers: Vec<LayerScanRecord>,
    /// Disk strip is being built in the background after scan.
    #[serde(default)]
    pub disk_layout_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_layout_progress: Option<DiskLayoutProgressState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskLayoutProgressState {
    pub files_processed: usize,
    pub files_total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerScanRecord {
    pub layer: u8,
    pub completed_at_ms: u64,
    pub recoverable_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatLine {
    pub role: String,
    pub content: String,
    /// Set when `role == "tool_call"` — raw function name from the LLM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// `None` = in progress, `Some(true/false)` = finished ok / failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_ok: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmPrompt {
    pub title: String,
    pub body: String,
    pub yes_label: String,
    pub no_label: String,
}

impl AgentSession {
    pub fn new(output_dir: String, carve_threads: usize, probe_workers: Option<usize>) -> Self {
        Self {
            phase: AgentPhase::Welcome,
            intent: None,
            intent_mode: None,
            search_profile: None,
            feature_hits: None,
            selected_mft_ids: None,
            target_open_path: None,
            target_display: None,
            probe: None,
            risk_confirmed: false,
            current_layer: 1,
            last_scan: None,
            output_dir,
            carve_threads,
            probe_workers,
            messages: Vec::new(),
            pending_confirm: None,
            busy: false,
            status_line: None,
            scan_layers: Vec::new(),
            disk_layout_pending: false,
            disk_layout_progress: None,
        }
    }

    pub fn record_layer_scan(&mut self, layer: u8, recoverable_count: usize) {
        let completed_at_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        self.scan_layers.retain(|r| r.layer != layer);
        self.scan_layers.push(LayerScanRecord {
            layer,
            completed_at_ms,
            recoverable_count,
        });
        self.scan_layers.sort_by_key(|r| r.layer);
    }

    /// Lean session for Web/SSE: keeps scan summary, disk layout, and layer history;
    /// drops per-file lists (use `GET /sessions/:id/scan` for the catalog).
    pub fn for_web_transport(&self) -> Self {
        let mut s = self.clone();
        if let Some(scan) = s.last_scan.as_mut() {
            scan.files.clear();
        }
        s
    }

    pub(crate) fn set_activity(&mut self, busy: bool, status_line: Option<String>) {
        self.busy = busy;
        self.status_line = status_line;
    }

    pub fn push_message(&mut self, role: impl Into<String>, content: impl Into<String>) {
        self.messages.push(ChatLine {
            role: role.into(),
            content: content.into(),
            tool_name: None,
            tool_ok: None,
        });
    }

    pub fn push_tool_call(&mut self, name: impl Into<String>, detail: impl Into<String>) {
        self.messages.push(ChatLine {
            role: "tool_call".into(),
            content: detail.into(),
            tool_name: Some(name.into()),
            tool_ok: None,
        });
    }

    pub fn finish_last_tool_call(&mut self, detail: impl Into<String>, ok: bool) {
        for line in self.messages.iter_mut().rev() {
            if line.role == "tool_call" && line.tool_ok.is_none() {
                line.content = detail.into();
                line.tool_ok = Some(ok);
                return;
            }
        }
    }

    /// Finish a specific in-progress tool call by name (safe when multiple tools are open).
    pub fn finish_tool_call(
        &mut self,
        name: &str,
        detail: impl Into<String>,
        ok: bool,
    ) {
        for line in self.messages.iter_mut().rev() {
            if line.role == "tool_call"
                && line.tool_ok.is_none()
                && line.tool_name.as_deref() == Some(name)
            {
                line.content = detail.into();
                line.tool_ok = Some(ok);
                return;
            }
        }
    }

    pub fn recovery_layer(&self) -> RecoveryLayer {
        match self.current_layer {
            2 => RecoveryLayer::Layer2,
            3 => RecoveryLayer::Layer3,
            _ => RecoveryLayer::Layer1,
        }
    }

    pub fn layer_label(&self) -> &'static str {
        match self.current_layer {
            1 => "快速扫描 (Layer 1)",
            2 => "加深扫描 (Layer 2)",
            3 => "深度扫描 (Layer 3)",
            _ => "扫描",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_last_tool_call_skips_interleaved_assistant_message() {
        let mut session = AgentSession::new("/tmp/out".into(), 1, None);
        session.push_tool_call("set_target", "X:/usb.img · 调用中…");
        session.push_message("assistant", "probe summary");
        session.finish_tool_call("set_target", "X:/usb.img — 已设置并完成探测", true);
        let tool = session
            .messages
            .iter()
            .find(|m| m.tool_name.as_deref() == Some("set_target"))
            .expect("tool line");
        assert_eq!(tool.tool_ok, Some(true));
        assert!(tool.content.contains("已设置"));
    }

    #[test]
    fn finish_tool_call_by_name_leaves_later_confirm_pending() {
        let mut session = AgentSession::new("/tmp/out".into(), 1, None);
        session.push_tool_call("set_target", "x:/usb.img · 调用中…");
        session.push_message("assistant", "probe summary");
        session.push_tool_call(
            "request_scan_confirm",
            "等待用户确认是否继续扫描",
        );
        session.finish_tool_call("set_target", "x:/usb.img — 已设置并完成探测", true);

        let set = session
            .messages
            .iter()
            .find(|m| m.tool_name.as_deref() == Some("set_target"))
            .unwrap();
        assert_eq!(set.tool_ok, Some(true));

        let confirm = session
            .messages
            .iter()
            .find(|m| m.tool_name.as_deref() == Some("request_scan_confirm"))
            .unwrap();
        assert_eq!(confirm.tool_ok, None);
    }

    #[test]
    fn for_web_transport_strips_scan_files() {
        use baize_core::ScanResult;
        let mut session = AgentSession::new("/tmp/out".into(), 1, None);
        session.last_scan = Some(ScanResult {
            image: "x.img".into(),
            layer: 2,
            warnings: vec![],
            tree_stats: None,
            carve_stats: None,
            deleted_count: 10,
            recoverable_count: 5,
            files: vec![baize_core::DeletedFileInfo {
                mft_index: 1,
                disk_offset: None,
                path: "\\a.txt".into(),
                file_name: "a.txt".into(),
                size: 1,
                recoverable: true,
                reason: None,
                modified: None,
                path_confidence: None,
                output_layout: None,
                flat_reason: None,
                integrity: None,
                carve_id: None,
                file_type: None,
                corrected_file_type: None,
                corrected_extension: None,
                quality_score: None,
                quality_reason: None,
                source: None,
                llm_summary: None,
                llm_renamed: None,
                llm_suggested_path: None,
                llm_path_confidence: None,
                llm_path_reason: None,
            }],
            triage_summary: None,
            disk_layout: None,
        });
        let web = session.for_web_transport();
        assert!(web.last_scan.as_ref().unwrap().files.is_empty());
        assert_eq!(web.last_scan.as_ref().unwrap().recoverable_count, 5);
    }
}
