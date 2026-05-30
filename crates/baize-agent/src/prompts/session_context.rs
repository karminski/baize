use crate::session::{AgentPhase, AgentSession};

pub fn phase_display_name(phase: AgentPhase) -> &'static str {
    match phase {
        AgentPhase::Welcome => "欢迎",
        AgentPhase::Intent => "了解恢复需求",
        AgentPhase::PickTarget => "选择磁盘或镜像",
        AgentPhase::ProbeTarget => "检查目标状态",
        AgentPhase::ConfirmRisk => "等待用户确认",
        AgentPhase::PlanScan => "准备扫描",
        AgentPhase::Scanning => "正在扫描",
        AgentPhase::Review => "查看扫描结果",
        AgentPhase::FeatureSearch => "特征检索",
        AgentPhase::FeatureConfirm => "确认候选文件",
        AgentPhase::Decide => "决定恢复或加深",
        AgentPhase::Recovering => "正在恢复文件",
        AgentPhase::Done => "会话结束",
    }
}

pub fn session_context_block(session: &AgentSession) -> String {
    let mut lines = vec![format!(
        "【当前状态】阶段：{}",
        phase_display_name(session.phase)
    )];

    if let Some(intent) = &session.intent {
        lines.push(format!("已记录意图：{intent}"));
    }
    if let Some(mode) = session.intent_mode {
        lines.push(format!("检索模式：{mode:?}"));
    }
    if let Some(profile) = &session.search_profile {
        if !profile.must_contain.is_empty() {
            lines.push(format!("必须包含：{}", profile.must_contain.join(", ")));
        }
        if let Some(limit) = profile.file_probe_limit {
            lines.push(format!("文件读取上限：{} MB", limit / (1024 * 1024)));
        }
    }
    if let Some(hits) = &session.feature_hits {
        lines.push(format!("特征命中：{} 个候选", hits.len()));
    }
    if let Some(t) = &session.target_display {
        lines.push(format!("已选目标：{t}"));
    }
    if let Some(probe) = &session.probe {
        lines.push(format!(
            "探测：{} | fs={} | NTFS={} | 容量={}/可用={} | 在线盘={}",
            probe.display_name,
            probe.fs_type.as_deref().unwrap_or("?"),
            probe.ntfs,
            format_bytes(probe.total_bytes),
            format_bytes(probe.free_bytes),
            probe.is_live_volume
        ));
    }

    lines.push(format!("【本阶段必须完成】{}", required_actions(session)));
    lines.join("\n")
}

fn required_actions(session: &AgentSession) -> &'static str {
    match session.phase {
        AgentPhase::Intent => {
            "调用 capture_intent 或 capture_search_clues。Word/Excel/PDF 先问大概多大（MB）；不确定则默认 2MB（不传 file_probe_mb）。若用户已提到盘符，线索里要写明。"
        }
        AgentPhase::PickTarget => {
            "若用户提到盘符，必须 set_target（path 如 H:）；会自动探测。list_volumes 不能用来判断 NTFS。未选目标前不要描述磁盘详情。"
        }
        AgentPhase::ProbeTarget => {
            "根据 set_target 返回的 JSON 说明磁盘状态；禁止调用 schedule_scan，系统会发起 request_scan_confirm 等待用户点击确认。"
        }
        AgentPhase::ConfirmRisk => {
            "request_scan_confirm 已发出，必须等待用户在界面点击「继续扫描」，禁止调用 schedule_scan。"
        }
        AgentPhase::PlanScan => {
            "用户已确认，扫描应已自动开始；若仍在 PlanScan，可调用 schedule_scan。"
        }
        AgentPhase::Review => {
            "若 intent_mode 为特征检索：先 capture_search_clues（可选 file_probe_mb），再 search_by_features（后台）。否则用 get_scan_digest / search_files 总结。用户从侧边栏点恢复或指定文件名时，消息会含 mft_index 与完整路径，直接 recover_selected(mft_ids) 恢复，勿重复确认。若 Layer 1 未找到目标文件，向用户说明 Layer 2/3 区别，并调用 schedule_deeper_scan + schedule_scan。"
        }
        AgentPhase::FeatureSearch => {
            "调用 search_by_features 启动检索；勿恢复全部文件。"
        }
        AgentPhase::FeatureConfirm => {
            "展示 feature_hits；用户确认后 recover_selected(mft_ids)。preview_candidate 会解压 docx/xlsx 或解析 PDF 提取可读正文（不是原始二进制）。若 feature_hits 为空且 current_layer<3，向用户解释 Layer 1 的局限，建议 schedule_deeper_scan 后 schedule_scan 进入更深扫描层。"
        }
        AgentPhase::Decide => "用户可选 start_recover、recover_selected、schedule_deeper_scan 或 end_session。",
        AgentPhase::Scanning | AgentPhase::Recovering => {
            "本阶段由程序处理，不要调用工具。"
        }
        AgentPhase::Welcome | AgentPhase::Done => "按提示引导用户。",
    }
}

fn format_bytes(n: u64) -> String {
    const GB: u64 = 1024 * 1024 * 1024;
    const MB: u64 = 1024 * 1024;
    if n >= GB {
        format!("{:.1} GB", n as f64 / GB as f64)
    } else if n >= MB {
        format!("{:.1} MB", n as f64 / MB as f64)
    } else {
        format!("{n} B")
    }
}

pub fn build_status_lines(session: &AgentSession) -> Vec<String> {
    let mut lines = vec![format!("阶段: {}", phase_display_name(session.phase))];

    if let Some(intent) = &session.intent {
        lines.push(format!("意图: {intent}"));
    }
    if let Some(t) = &session.target_display {
        lines.push(format!("目标: {t}"));
    }

    if let Some(probe) = &session.probe {
        let fs = if probe.ntfs {
            "NTFS（可恢复）"
        } else {
            "非 NTFS"
        };
        lines.push(format!("文件系统: {fs}"));
        lines.push(format!("容量: {}", format_bytes(probe.total_bytes)));
        if probe.is_live_volume {
            lines.push("类型: 在线磁盘（只读）".into());
        }
    }

    match session.phase {
        AgentPhase::Scanning => {
            lines.push(format!("扫描层: {}", session.layer_label()));
            lines.push("状态: 扫描进行中…".into());
        }
        AgentPhase::Review
        | AgentPhase::FeatureSearch
        | AgentPhase::FeatureConfirm
        | AgentPhase::Decide
        | AgentPhase::Recovering
        | AgentPhase::Done => {
            lines.push(format!("扫描层: {}", session.layer_label()));
            if let Some(scan) = &session.last_scan {
                lines.push(format!(
                    "结果: {} 可恢复 / {} 项",
                    scan.recoverable_count, scan.deleted_count
                ));
            }
        }
        AgentPhase::PlanScan => {
            lines.push(format!("待执行: {}", session.layer_label()));
        }
        _ => {
            lines.push("扫描: 尚未开始".into());
        }
    }

    lines
}
