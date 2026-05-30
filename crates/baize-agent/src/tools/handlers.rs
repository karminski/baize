use crate::digest::{build_scan_digest, filter_candidates, scan_digest_json, truncate_json_for_tool};
use super::normalize::{enrich_set_target_args, normalize_tool_name};
use crate::error::{AgentError, Result};
use crate::fsm::{
    advance_after_intent, advance_after_target_set, advance_to_decide, advance_to_feature_confirm,
    advance_to_feature_search, apply_probe_result, deepen_scan, end_session,
};
use crate::session::{AgentSession, IntentMode};
use baize_core::{
    format_file_preview, parse_profile, search_by_features, FeatureSearchOptions,
    FeatureSearchProgressReporter, RecoveryLayer, SearchProfile,
};
use std::sync::Arc;
use baize_llm::{LlmClient, LlmConfig};
use baize_io::{
    drive_letter_for_display, is_windows_volume_path, list_recent_images, list_volumes,
    normalize_windows_volume, probe_target, record_recent_image, TargetKind,
};
use serde_json::Value;
use std::path::Path;

#[derive(Debug)]
pub enum ToolAction {
    None,
    StartScan,
    StartFeatureSearch,
    StartRecover {
        recover_all: bool,
        mft_ids: Option<Vec<u64>>,
    },
}

pub struct ToolOutcome {
    pub result_json: String,
    pub action: ToolAction,
}

/// Snapshot of session fields needed to run a scan without holding the session lock.
#[derive(Debug, Clone)]
pub struct ScanJob {
    pub path: String,
    pub layer: RecoveryLayer,
    pub carve_threads: usize,
}

impl ScanJob {
    pub fn from_session(session: &AgentSession) -> Result<Self> {
        let path = session
            .target_open_path
            .clone()
            .ok_or_else(|| AgentError::Message("no target".into()))?;
        Ok(Self {
            path,
            layer: session.recovery_layer(),
            carve_threads: session.carve_threads,
        })
    }
}

/// Run scan without locking `AgentSession` (safe for background threads + live TUI).
pub fn run_scan_job(
    job: &ScanJob,
    progress: Option<&dyn baize_io::ScanProgress>,
) -> Result<baize_core::ScanResult> {
    let carve = baize_ntfs::CarveOptions {
        workers: job.carve_threads,
        ..Default::default()
    }
    .normalized();
    baize_core::scan_with_layer(
        Path::new(&job.path),
        job.layer,
        progress,
        carve,
    )
    .map_err(AgentError::Core)
}

pub fn execute_tool(session: &mut AgentSession, name: &str, args: &str) -> Result<ToolOutcome> {
    let mut args: Value = if args.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(args).map_err(|e| AgentError::Message(format!("bad tool args: {e}")))?
    };

    let canonical = normalize_tool_name(name);
    if canonical != name {
        tracing::info!(requested = %name, canonical = %canonical, "normalized tool name");
    }
    if canonical == "set_target" {
        args = enrich_set_target_args(args, session);
    }

    match canonical {
        "capture_intent" => {
            let intent = args["intent"].as_str().unwrap_or("").to_string();
            session.intent = Some(intent.clone());
            if suggests_full_recover(&intent) {
                session.intent_mode = Some(IntentMode::FullRecover);
            } else if suggests_feature_search(&intent) {
                session.intent_mode = Some(IntentMode::FeatureSearch);
            } else if suggests_filename_recovery(&intent) {
                session.intent_mode = Some(IntentMode::Filename);
            }
            advance_after_intent(session);
            Ok(ToolOutcome {
                result_json: serde_json::json!({
                    "ok": true,
                    "intent": intent,
                    "suggest_feature_search": session.intent_mode == Some(IntentMode::FeatureSearch)
                })
                .to_string(),
                action: ToolAction::None,
            })
        }
        "capture_search_clues" => {
            let clues = args["clues"]
                .as_str()
                .or_else(|| args["intent"].as_str())
                .unwrap_or("")
                .to_string();
            if clues.is_empty() {
                return Err(AgentError::Message("clues is required".into()));
            }
            let (mut profile, opts) = build_search_profile(session, &clues)?;
            let mb = args
                .get("file_probe_mb")
                .and_then(|v| v.as_u64())
                .or_else(|| args.get("office_probe_mb").and_then(|v| v.as_u64()));
            if let Some(mb) = mb {
                if mb > 0 {
                    profile.file_probe_limit = Some((mb as usize).saturating_mul(1024 * 1024));
                }
            }
            session.search_profile = Some(profile.clone());
            session.intent = Some(clues.clone());
            session.intent_mode = Some(IntentMode::FeatureSearch);
            if session.last_scan.is_some() {
                advance_to_feature_search(session);
            } else {
                advance_after_intent(session);
            }
            Ok(ToolOutcome {
                result_json: serde_json::json!({
                    "ok": true,
                    "profile": profile,
                    "enable_llm_rank": opts.enable_llm_rank
                })
                .to_string(),
                action: ToolAction::None,
            })
        }
        "search_by_features" => {
            let clues = args["clues"].as_str();
            if let Some(c) = clues {
                let (profile, _) = build_search_profile(session, c)?;
                session.search_profile = Some(profile);
            }
            session
                .search_profile
                .clone()
                .ok_or_else(|| AgentError::Message("no search profile; call capture_search_clues first".into()))?;
            session
                .last_scan
                .as_ref()
                .ok_or_else(|| AgentError::Message("no scan results yet".into()))?;
            Ok(ToolOutcome {
                result_json: r#"{"ok":true,"status":"feature_search_scheduled"}"#.into(),
                action: ToolAction::StartFeatureSearch,
            })
        }
        "preview_candidate" => {
            let mft_index = args["mft_index"]
                .as_u64()
                .ok_or_else(|| AgentError::Message("mft_index required".into()))?;
            let sample = preview_candidate_content(session, mft_index)?;
            Ok(ToolOutcome {
                result_json: truncate_json_for_tool(
                    serde_json::json!({
                        "ok": true,
                        "mft_index": mft_index,
                        "sample": sample
                    })
                    .to_string(),
                ),
                action: ToolAction::None,
            })
        }
        "recover_selected" => {
            let ids: Vec<u64> = args["mft_ids"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_u64())
                        .collect()
                })
                .unwrap_or_default();
            if ids.is_empty() {
                return Err(AgentError::Message("mft_ids array required".into()));
            }
            session.selected_mft_ids = Some(ids.clone());
            advance_to_decide(session);
            Ok(ToolOutcome {
                result_json: serde_json::json!({ "ok": true, "mft_ids": ids }).to_string(),
                action: ToolAction::StartRecover {
                    recover_all: false,
                    mft_ids: Some(ids),
                },
            })
        }
        "list_volumes" => {
            let vols = list_volumes().map_err(AgentError::Io)?;
            Ok(ToolOutcome {
                result_json: serde_json::to_string(&vols).unwrap_or_else(|_| "[]".into()),
                action: ToolAction::None,
            })
        }
        "list_recent_images" => {
            let imgs = list_recent_images(10);
            Ok(ToolOutcome {
                result_json: serde_json::to_string(&imgs).unwrap_or_else(|_| "[]".into()),
                action: ToolAction::None,
            })
        }
        "set_target" => {
            let path = args["path"].as_str().unwrap_or("").trim().to_string();
            if path.is_empty() {
                return Err(AgentError::Message("path is required".into()));
            }
            let (display, open_path) = resolve_target_paths(&path)?;
            session.target_display = Some(display);
            session.target_open_path = Some(open_path);
            advance_after_target_set(session);
            let outcome = run_probe_for_session(session)?;
            if session
                .probe
                .as_ref()
                .is_some_and(|p| p.target_kind == TargetKind::ImageFile)
            {
                if let Some(path) = session.target_open_path.as_deref() {
                    let _ = record_recent_image(path);
                }
            }
            Ok(outcome)
        }
        "probe_target" => run_probe_for_session(session),
        "present_scan_plan" => {
            let summary = args["summary"].as_str().unwrap_or("即将开始扫描");
            Ok(ToolOutcome {
                result_json: serde_json::json!({
                    "ok": true,
                    "layer": session.current_layer,
                    "summary": summary
                })
                .to_string(),
                action: ToolAction::None,
            })
        }
        "get_scan_digest" => {
            let digest = session
                .last_scan
                .as_ref()
                .map(build_scan_digest)
                .ok_or_else(|| AgentError::Message("no scan results yet".into()))?;
            Ok(ToolOutcome {
                result_json: truncate_json_for_tool(
                    serde_json::to_string(&digest).unwrap_or_default(),
                ),
                action: ToolAction::None,
            })
        }
        "search_files" => {
            let pattern = args["pattern"].as_str().unwrap_or("");
            let scan = session
                .last_scan
                .as_ref()
                .ok_or_else(|| AgentError::Message("no scan results yet".into()))?;
            let hits = filter_candidates(scan, pattern);
            Ok(ToolOutcome {
                result_json: truncate_json_for_tool(
                    serde_json::to_string(&hits).unwrap_or_default(),
                ),
                action: ToolAction::None,
            })
        }
        "schedule_scan" => {
            if !session.risk_confirmed {
                return Ok(ToolOutcome {
                    result_json: serde_json::json!({
                        "ok": false,
                        "error": "scan_not_confirmed",
                        "message": "User must confirm via UI before scan starts"
                    })
                    .to_string(),
                    action: ToolAction::None,
                });
            }
            Ok(ToolOutcome {
                result_json: r#"{"ok":true,"status":"scan_scheduled"}"#.into(),
                action: ToolAction::StartScan,
            })
        }
        "start_recover" => {
            let recover_all = args["recover_all"].as_bool().unwrap_or(true);
            let mft_ids = if recover_all {
                None
            } else {
                session.selected_mft_ids.clone()
            };
            advance_to_decide(session);
            Ok(ToolOutcome {
                result_json: serde_json::json!({ "ok": true, "recover_all": recover_all })
                    .to_string(),
                action: ToolAction::StartRecover {
                    recover_all,
                    mft_ids,
                },
            })
        }
        "schedule_deeper_scan" => {
            deepen_scan(session);
            let layer = session.current_layer;
            Ok(ToolOutcome {
                result_json: serde_json::json!({
                    "ok": true,
                    "deeper_scheduled": true,
                    "layer": layer,
                    "label": session.layer_label()
                })
                .to_string(),
                action: if session.risk_confirmed {
                    ToolAction::StartScan
                } else {
                    ToolAction::None
                },
            })
        }
        "end_session" => {
            end_session(session);
            Ok(ToolOutcome {
                result_json: r#"{"ok":true,"ended":true}"#.into(),
                action: ToolAction::None,
            })
        }
        other => Err(AgentError::Message(format!("unknown tool: {other}"))),
    }
}

use serde_json::json;

fn resolve_target_paths(path: &str) -> Result<(String, String)> {
    let p = Path::new(path);
    if is_windows_volume_path(p) {
        let norm = normalize_windows_volume(path).map_err(AgentError::Io)?;
        let open = norm.display().to_string();
        let display = drive_letter_for_display(&norm).unwrap_or_else(|| path.to_string());
        return Ok((display, open));
    }
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        let norm = normalize_windows_volume(trimmed).map_err(AgentError::Io)?;
        let open = norm.display().to_string();
        let display = drive_letter_for_display(&norm).unwrap_or_else(|| trimmed.to_string());
        return Ok((display, open));
    }
    Ok((path.to_string(), path.to_string()))
}

fn run_probe_for_session(session: &mut AgentSession) -> Result<ToolOutcome> {
    let path = session
        .target_open_path
        .as_deref()
        .ok_or_else(|| AgentError::Message("no target set".into()))?;
    let probe = probe_target(path).map_err(AgentError::Io)?;
    let result_json = serde_json::to_string(&probe).unwrap_or_default();
    apply_probe_result(session, probe);
    Ok(ToolOutcome {
        result_json,
        action: ToolAction::None,
    })
}

pub fn run_scan_blocking(
    session: &AgentSession,
    progress: Option<&dyn baize_io::ScanProgress>,
) -> Result<baize_core::ScanResult> {
    run_scan_job(&ScanJob::from_session(session)?, progress)
}

#[derive(Debug, Clone)]
pub struct RecoverJob {
    pub path: String,
    pub output_dir: String,
    pub layer: RecoveryLayer,
    pub carve_threads: usize,
    pub mft_ids: Option<Vec<u64>>,
}

impl RecoverJob {
    pub fn from_session(session: &AgentSession) -> Result<Self> {
        let path = session
            .target_open_path
            .clone()
            .ok_or_else(|| AgentError::Message("no target".into()))?;
        Ok(Self {
            path,
            output_dir: session.output_dir.clone(),
            layer: session.recovery_layer(),
            carve_threads: session.carve_threads,
            mft_ids: session.selected_mft_ids.clone(),
        })
    }
}

pub fn run_recover_job(
    job: &RecoverJob,
    progress: Option<&dyn baize_io::ScanProgress>,
) -> Result<baize_core::RecoverResult> {
    let carve = baize_ntfs::CarveOptions {
        workers: job.carve_threads,
        ..Default::default()
    }
    .normalized();
    let llm = baize_core::LlmRecoverOptions::default();
    let ids_ref = job.mft_ids.as_deref();
    baize_core::recover_with_layer(
        Path::new(&job.path),
        &job.output_dir,
        job.layer,
        ids_ref,
        &llm,
        progress,
        carve,
    )
    .map_err(AgentError::Core)
}

#[derive(Clone)]
pub struct FeatureSearchJob {
    pub path: String,
    pub scan: baize_core::ScanResult,
    pub profile: SearchProfile,
    pub opts: FeatureSearchOptions,
}

impl FeatureSearchJob {
    pub fn from_session(session: &AgentSession) -> Result<Self> {
        let path = session
            .target_open_path
            .clone()
            .ok_or_else(|| AgentError::Message("no target".into()))?;
        let scan = session
            .last_scan
            .clone()
            .ok_or_else(|| AgentError::Message("no scan results yet".into()))?;
        let profile = session
            .search_profile
            .clone()
            .ok_or_else(|| AgentError::Message("no search profile".into()))?;
        let mut opts = feature_search_opts_for_session(session);
        opts.llm_client = optional_agent_llm_client();
        Ok(Self {
            path,
            scan,
            profile,
            opts,
        })
    }
}

pub fn run_feature_search_job(
    job: &FeatureSearchJob,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<baize_core::ContentHit>> {
    search_by_features(
        Path::new(&job.path),
        &job.scan,
        job.profile.clone(),
        job.opts.clone(),
        progress,
    )
    .map_err(AgentError::Core)
}

pub fn after_feature_search_complete(
    session: &mut AgentSession,
    hits: Vec<baize_core::ContentHit>,
) {
    session.feature_hits = Some(hits);
    advance_to_feature_confirm(session);
}

pub fn format_feature_hits_summary(
    hits: &[baize_core::ContentHit],
    profile: Option<&SearchProfile>,
    current_layer: u8,
) -> String {
    if hits.is_empty() {
        let mut msg = format!(
            "特征检索未找到匹配文件（当前 {}）。可以补充线索后再次 search_by_features。",
            layer_label(current_layer)
        );
        if profile.map(profile_targets_file_probe).unwrap_or(false) {
            msg.push_str(
                "\n\n若文件是 Word/Excel/PDF 且较大，可告知大概大小（如 8MB）后重新检索；不确定也可以说「用更大上限重试」。默认读取上限为 2MB。",
            );
            msg.push_str(
                "\n若目标为加密 PDF，正文无法检索，请提供文件名/路径线索或解密后再试。",
            );
        }
        if current_layer < 3 {
            msg.push_str(
                "\n\nLayer 1 只能检索「目录树中仍可见的已删除项」。若分区曾被快速格式化、或文件已从 MFT 索引中消失，需要更深扫描：",
            );
            if current_layer <= 1 {
                msg.push_str(
                    "\n- **Layer 2**：快速格式化后全盘 MFT 残骸扫描，尽力重建路径",
                );
            }
            if current_layer <= 2 {
                msg.push_str(
                    "\n- **Layer 3**：深度签名扫描（carving），适合严重损坏或 Layer 2 仍无结果",
                );
            }
            msg.push_str(&format!(
                "\n\n你可以说「加深扫描」或「用 Layer {} 再试」，我会切换到 {} 并重新扫描。",
                current_layer + 1,
                layer_label(current_layer + 1)
            ));
        } else {
            msg.push_str("\n\n已是最深扫描层（Layer 3），可尝试补充文件名/路径线索或恢复全部候选。");
        }
        return msg;
    }
    let mut lines = vec![format!("找到 {} 个候选（按相关度排序）：", hits.len())];
    for (i, h) in hits.iter().take(8).enumerate() {
        let ev: Vec<String> = h
            .evidence
            .iter()
            .take(2)
            .map(|e| format!("{e:?}"))
            .collect();
        lines.push(format!(
            "{}. MFT {} score {:.0} — {} [{}]",
            i + 1,
            h.mft_index,
            h.score,
            h.path,
            ev.join("; ")
        ));
    }
    lines.push("请用户确认要恢复的 MFT 编号，然后调用 recover_selected。".into());
    lines.join("\n")
}

fn layer_label(layer: u8) -> &'static str {
    match layer {
        1 => "Layer 1 快速扫描",
        2 => "Layer 2 加深扫描",
        3 => "Layer 3 深度扫描",
        _ => "扫描",
    }
}

fn profile_targets_file_probe(profile: &SearchProfile) -> bool {
    profile.extensions.iter().any(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "docx" | "xlsx" | "doc" | "xls" | "pdf"
        )
    }) || profile.doc_kinds.iter().any(|k| {
        let l = k.to_ascii_lowercase();
        l.contains("word")
            || l.contains("excel")
            || l.contains("pdf")
            || l.contains("合同")
            || l.contains("contract")
            || l.contains("spreadsheet")
            || l.contains("扫描")
    })
}

pub fn run_recover_blocking(session: &AgentSession) -> Result<baize_core::RecoverResult> {
    run_recover_job(&RecoverJob::from_session(session)?, None)
}

/// `defer_disk_layout`: Web scan path uses bootstrap + background job; TUI uses immediate full build.
pub fn after_scan_complete(
    session: &mut AgentSession,
    mut result: baize_core::ScanResult,
    defer_disk_layout: bool,
) {
    if let Some(probe) = session.probe.as_ref() {
        if probe.total_bytes > 0 {
            let hints = session
                .target_open_path
                .as_deref()
                .map(baize_core::disk_layout_hints_from_image)
                .unwrap_or_default();
            if defer_disk_layout {
                result.disk_layout =
                    Some(baize_core::bootstrap_disk_layout(probe.total_bytes, &hints));
                session.disk_layout_pending = true;
                session.disk_layout_progress = Some(crate::session::DiskLayoutProgressState {
                    files_processed: 0,
                    files_total: result.files.len(),
                });
            } else {
                result.disk_layout = Some(baize_core::build_disk_layout(
                    &result,
                    probe.total_bytes,
                    &hints,
                ));
                session.disk_layout_pending = false;
                session.disk_layout_progress = None;
            }
        }
    }
    let layer = result.layer;
    let recoverable_count = result.recoverable_count;
    session.record_layer_scan(layer, recoverable_count);
    session.last_scan = Some(result);
    crate::fsm::finish_scan(session);
}

fn suggests_full_recover(text: &str) -> bool {
    let t = text.to_lowercase();
    ["全部", "所有文件", "整盘", "整个盘", "all files", "everything"]
        .iter()
        .any(|kw| t.contains(kw))
}

fn suggests_filename_recovery(text: &str) -> bool {
    let t = text.to_lowercase();
    [".doc", ".pdf", ".jpg", ".png", "文件名", "叫做", "名为"]
        .iter()
        .any(|kw| t.contains(kw))
        && !suggests_feature_search(&t)
}

fn suggests_feature_search(text: &str) -> bool {
    let t = text.to_lowercase();
    [
        "合同", "手机号", "电话", "不记得", "忘了", "忘记", "特征", "内容", "keyword", "phone",
        "contract",
    ]
    .iter()
    .any(|kw| t.contains(kw))
}

fn feature_search_opts_for_session(session: &AgentSession) -> FeatureSearchOptions {
    let mut opts = FeatureSearchOptions::from_env();
    if let Some(workers) = session.probe_workers {
        opts.probe_workers = workers;
    }
    opts
}

fn build_search_profile(
    session: &AgentSession,
    clues: &str,
) -> Result<(SearchProfile, FeatureSearchOptions)> {
    let mut opts = feature_search_opts_for_session(session);
    opts.llm_client = optional_agent_llm_client();
    let digest_json = session
        .last_scan
        .as_ref()
        .and_then(|s| scan_digest_json(s));
    let digest_ref = digest_json.as_deref();
    let profile = parse_profile(
        clues,
        opts.llm_client.as_ref(),
        opts.enable_llm_parse,
        digest_ref,
    )
    .map_err(AgentError::Core)?;
    Ok((profile, opts))
}

fn optional_agent_llm_client() -> Option<LlmClient> {
    let (config, _) = LlmConfig::from_env_with_report().ok()?;
    config.validate_for_use().ok()?;
    LlmClient::new(config).ok()
}

fn preview_candidate_content(session: &AgentSession, mft_index: u64) -> Result<String> {
    let path = session
        .target_open_path
        .as_deref()
        .ok_or_else(|| AgentError::Message("no target".into()))?;
    let scan = session
        .last_scan
        .as_ref()
        .ok_or_else(|| AgentError::Message("no scan".into()))?;
    let file = scan
        .files
        .iter()
        .find(|f| f.mft_index == mft_index)
        .ok_or_else(|| AgentError::Message("mft_index not in scan".into()))?;

    let max_read = session
        .search_profile
        .as_ref()
        .and_then(|p| p.file_probe_limit)
        .unwrap_or_else(|| FeatureSearchOptions::from_env().max_bytes_per_probe_file);

    let data = read_candidate_bytes(path, scan.layer, file, max_read)?;

    Ok(format_file_preview(
        &data,
        &file.path,
        file.file_type.as_deref(),
        session.search_profile.as_ref(),
        1200,
    ))
}

fn read_candidate_bytes(
    target_path: &str,
    layer: u8,
    file: &baize_core::DeletedFileInfo,
    max_read: usize,
) -> Result<Vec<u8>> {
    match layer {
        1 => {
            let mut vol = baize_ntfs::NtfsVolume::open_image(target_path)
                .map_err(|e| AgentError::Core(baize_core::CoreError::Ntfs(e)))?;
            let data = vol
                .read_file_data(file.mft_index)
                .map_err(|e| AgentError::Core(baize_core::CoreError::Ntfs(e)))?;
            Ok(truncate_bytes(data, max_read))
        }
        2 => {
            let mut vol = baize_ntfs::CarvedVolume::open_carve_with_options(
                target_path,
                baize_ntfs::CarveOptions::default(),
            )
            .map_err(|e| AgentError::Core(baize_core::CoreError::Ntfs(e)))?;
            let data = if let Some(off) = file.disk_offset {
                vol.read_data_at(off)
            } else {
                vol.read_data_by_mft_index(file.mft_index)
            }
            .map_err(|e| AgentError::Core(baize_core::CoreError::Ntfs(e)))?;
            Ok(truncate_bytes(data, max_read))
        }
        _ => Err(AgentError::Message(
            "preview_candidate supported on Layer 1–2 only".into(),
        )),
    }
}

fn truncate_bytes(data: Vec<u8>, max_read: usize) -> Vec<u8> {
    if data.len() <= max_read {
        data
    } else {
        data[..max_read].to_vec()
    }
}
