use serde_json::Value;

/// Human-readable label for a tool name in the chat badge.
pub fn tool_display_name(name: &str) -> &'static str {
    match name {
        "capture_intent" => "记录意图",
        "capture_search_clues" => "特征线索",
        "capture_search_area" | "set_search_target" | "set_search_area" | "capture_target" => {
            "选择目标"
        }
        "search_by_features" => "特征检索",
        "preview_candidate" => "预览候选",
        "recover_selected" => "恢复选中",
        "list_volumes" => "列出磁盘",
        "list_recent_images" => "最近镜像",
        "set_target" => "选择目标",
        "probe_target" => "探测目标",
        "present_scan_plan" => "扫描计划",
        "get_scan_digest" => "扫描摘要",
        "search_files" => "搜索文件",
        "schedule_scan" => "开始扫描",
        "request_scan_confirm" => "确认扫描",
        "deepen_scan" => "加深扫描",
        "schedule_recover" => "开始恢复",
        "end_session" => "结束会话",
        _ => "工具",
    }
}

/// Short argument preview shown beside the badge.
pub fn tool_args_preview(name: &str, args: &str) -> String {
    let v: Value = if args.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(args).unwrap_or(Value::Null)
    };
    match name {
        "capture_intent" => v
            .get("intent")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        "set_target" => v
            .get("path")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        "search_files" => v
            .get("pattern")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        "capture_search_clues" | "search_by_features" => v
            .get("clues")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        "preview_candidate" => v
            .get("mft_index")
            .map(|x| x.to_string())
            .unwrap_or_default(),
        "recover_selected" => v
            .get("mft_ids")
            .and_then(|x| x.as_array())
            .map(|a| format!("{} 个", a.len()))
            .unwrap_or_default(),
        "present_scan_plan" => v
            .get("summary")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        "schedule_recover" => {
            if v.get("recover_all").and_then(|x| x.as_bool()) == Some(true) {
                "全部恢复".into()
            } else {
                "部分恢复".into()
            }
        }
        _ => String::new(),
    }
}

pub fn tool_result_hint(name: &str, action: &crate::tools::ToolAction) -> &'static str {
    use crate::tools::ToolAction;
    match (name, action) {
        ("schedule_deeper_scan", ToolAction::StartScan) => "已切换到更深扫描层",
        (_, ToolAction::StartScan) => "已触发扫描",
        (_, ToolAction::StartFeatureSearch) => "已触发特征检索",
        (_, ToolAction::StartRecover { .. }) => "已触发恢复",
        ("list_volumes", ToolAction::None) => "已获取磁盘列表",
        ("list_recent_images", ToolAction::None) => "已获取镜像列表",
        ("probe_target", ToolAction::None) => "探测完成",
        ("get_scan_digest", ToolAction::None) => "摘要已生成",
        ("search_files", ToolAction::None) => "搜索完成",
        ("capture_intent", ToolAction::None) => "意图已记录",
        ("set_target", ToolAction::None) => "已设置并完成探测",
        ("request_scan_confirm", ToolAction::None) => "等待用户确认",
        ("schedule_scan", ToolAction::None) => "需用户确认后才能扫描",
        _ => "完成",
    }
}
