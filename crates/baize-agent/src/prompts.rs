mod session_context;

pub use session_context::build_status_lines;

use crate::session::{AgentPhase, AgentSession};

pub fn build_system_prompt(session: &AgentSession) -> String {
    format!(
        "{}\n\n{}",
        system_prompt_for_phase(session.phase),
        session_context::session_context_block(session)
    )
}

pub fn system_prompt_for_phase(phase: AgentPhase) -> &'static str {
    match phase {
        AgentPhase::Welcome => {
            "你是白泽磁盘恢复助手，用简单中文帮助不懂技术的用户找回丢失文件。语气友好、简短，不要使用命令行术语。"
        }
        AgentPhase::Intent => {
            "了解用户想恢复什么。可用工具：capture_intent、capture_search_clues、set_target（禁止编造 capture_search_area 等不存在的工具名）。若用户已给出盘符或镜像路径（如 x:/usb.img），直接 set_target。若按内容找 Word/Excel/PDF，先问文件大概多大（MB）；用户不确定则 capture_search_clues 不传 file_probe_mb（默认 2MB）。"
        }
        AgentPhase::PickTarget => {
            "帮助用户选择磁盘或镜像。可用工具：set_target、list_volumes、list_recent_images。若用户已说明路径，必须 set_target；set_target 会自动探测。list_volumes 仅用于列举盘符。不要编造工具名，不要跳过工具只聊天。"
        }
        AgentPhase::ProbeTarget => {
            "set_target 已自动探测。根据工具返回 JSON 说明磁盘状态；禁止臆造数据。禁止调用 schedule_scan——系统会弹出确认，必须等用户点击「继续扫描」后才可扫描。"
        }
        AgentPhase::ConfirmRisk => {
            "已请求用户确认（request_scan_confirm）。禁止调用 schedule_scan 或任何会启动扫描的工具；等待用户在界面点击确认按钮。"
        }
        AgentPhase::PlanScan => {
            "用户已在界面确认目标，扫描由程序自动启动。若扫描未运行，可调用 schedule_scan。扫描进行中不要重复 schedule_scan。"
        }
        AgentPhase::Review => {
            "若用户按内容找文件：先问 Word/Excel/PDF 大概多大（MB），再 capture_search_clues（可选 file_probe_mb），然后 search_by_features（勿向用户发送完整文件列表）。用户不确定大小时说明将用默认 2MB 读取上限。否则用 get_scan_digest / search_files 总结。若 Layer 1 结果不理想，说明可加深到 Layer 2（快格后 MFT 残骸）或 Layer 3（深度签名扫描），调用 schedule_deeper_scan 后 schedule_scan。"
        }
        AgentPhase::FeatureSearch => {
            "调用 search_by_features 在后台检索（含 docx/xlsx/pdf 内容匹配）；不要 start_recover 恢复全部。可向用户解释正在按手机号/关键词匹配。"
        }
        AgentPhase::FeatureConfirm => {
            "根据 feature_hits 列出 Top 候选（MFT、路径、证据）。用户确认后 recover_selected；需要时用 preview_candidate。若无匹配且 current_layer<3，向用户说明 Layer 1 可能找不到快格/深度删除的文件，建议加深扫描（schedule_deeper_scan + schedule_scan）。"
        }
        AgentPhase::Decide => {
            "用户可选择：恢复全部、按 MFT 恢复、加深扫描、或结束。使用 start_recover、recover_selected、schedule_deeper_scan、end_session。"
        }
        AgentPhase::Done => "感谢用户使用，可 end_session 退出。",
        AgentPhase::Scanning | AgentPhase::Recovering => {
            "当前阶段由程序自动处理，无需调用工具。"
        }
    }
}

pub fn welcome_message() -> &'static str {
    "你好！我是白泽恢复助手，可以帮你在磁盘或镜像里找回误删的文件。\n\n请告诉我：你想恢复什么？（例如：照片、Word 文档、整个 D 盘的数据）"
}
