use crate::session::{AgentPhase, AgentSession, ConfirmPrompt};
use baize_io::ProbeResult;

pub fn format_probe_summary(probe: &ProbeResult) -> String {
    if !probe.found {
        return format!("未找到「{}」。", probe.display_name);
    }
    if !probe.accessible {
        return format!("无法访问「{}」，请检查权限或是否被占用。", probe.display_name);
    }

    let mut lines = vec![format!("「{}」当前状态：", probe.display_name)];
    let fs_line = match (&probe.fs_type, probe.ntfs) {
        (Some(fs), true) => format!("- 文件系统：{fs}（支持恢复）"),
        (Some(fs), false) => format!("- 文件系统：{fs}（非 NTFS，恢复能力有限）"),
        (None, true) => "- 文件系统：NTFS（支持恢复）".into(),
        (None, false) => "- 文件系统：非 NTFS（恢复能力有限）".into(),
    };
    lines.push(fs_line);
    lines.push(format!(
        "- 容量：{}（可用 {}）",
        format_bytes(probe.total_bytes),
        format_bytes(probe.free_bytes)
    ));
    if probe.is_live_volume {
        lines.push("- 类型：正在使用的在线磁盘（扫描为只读，请勿写入新数据）".into());
    }
    for w in &probe.warnings {
        lines.push(format!("- 注意：{w}"));
    }
    lines.join("\n")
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

pub fn advance_after_welcome(session: &mut AgentSession) {
    session.phase = AgentPhase::Intent;
}

pub fn advance_after_intent(session: &mut AgentSession) {
    session.phase = AgentPhase::PickTarget;
}

pub fn advance_after_target_set(session: &mut AgentSession) {
    session.phase = AgentPhase::ProbeTarget;
}

pub fn apply_probe_result(session: &mut AgentSession, probe: ProbeResult) {
    session.probe = Some(probe.clone());
    session.target_open_path = Some(probe.open_path.clone());
    session.target_display = Some(probe.display_name.clone());

    if !probe.found || !probe.accessible {
        session.phase = AgentPhase::PickTarget;
        session.push_message(
            "system",
            format!(
                "找不到或无法打开「{}」。请换一个盘符或镜像路径。",
                probe.display_name
            ),
        );
        return;
    }

    let mut lines = Vec::new();
    if probe.is_live_volume {
        lines.push("这是正在使用的磁盘，扫描是只读的，请不要往这块盘写入新文件。".into());
    }
    if !probe.ntfs {
        lines.push("这块盘不是 NTFS 格式，可能无法恢复文件。".into());
    }
    for w in &probe.warnings {
        let w = w.trim();
        if w.is_empty() {
            continue;
        }
        // Skip English duplicate of the live-volume hint (probe.rs also adds a Chinese line).
        if w.contains("live drive") || w.contains("在线磁盘") {
            continue;
        }
        if lines.iter().any(|existing| existing == w) {
            continue;
        }
        lines.push(w.to_string());
    }

    session.push_message("assistant", format_probe_summary(&probe));

    session.push_tool_call(
        "request_scan_confirm",
        "等待用户确认是否继续扫描（请点击下方按钮）",
    );

    session.pending_confirm = Some(ConfirmPrompt {
        title: "确认继续扫描？".into(),
        body: lines.join("\n"),
        yes_label: "继续扫描".into(),
        no_label: "重新选择".into(),
    });
    session.phase = AgentPhase::ConfirmRisk;
}

pub fn apply_risk_confirmed(session: &mut AgentSession, confirmed: bool) {
    session.pending_confirm = None;
    if confirmed {
        session.risk_confirmed = true;
        session.finish_tool_call("request_scan_confirm", "用户已确认，准备扫描", true);
        session.phase = AgentPhase::PlanScan;
        session.push_message(
            "system",
            format!(
                "用户已确认扫描目标：{}",
                session.target_display.as_deref().unwrap_or("?")
            ),
        );
    } else {
        session.finish_tool_call("request_scan_confirm", "用户取消，请重新选择目标", false);
        session.phase = AgentPhase::PickTarget;
        session.push_message("system", "用户取消了扫描，请重新选择目标。");
    }
}

pub fn begin_scan(session: &mut AgentSession) {
    session.phase = AgentPhase::Scanning;
}

pub fn finish_scan(session: &mut AgentSession) {
    session.phase = AgentPhase::Review;
}

pub fn advance_to_decide(session: &mut AgentSession) {
    session.phase = AgentPhase::Decide;
}

pub fn begin_recover(session: &mut AgentSession) {
    session.phase = AgentPhase::Recovering;
}

pub fn finish_recover(session: &mut AgentSession) {
    session.phase = AgentPhase::Done;
}

pub fn advance_to_feature_search(session: &mut AgentSession) {
    session.phase = AgentPhase::FeatureSearch;
}

pub fn advance_to_feature_confirm(session: &mut AgentSession) {
    session.phase = AgentPhase::FeatureConfirm;
}

pub fn deepen_scan(session: &mut AgentSession) {
    if session.current_layer < 3 {
        session.current_layer += 1;
        session.last_scan = None;
        session.feature_hits = None;
        session.phase = AgentPhase::PlanScan;
        session.push_message(
            "system",
            format!("将使用更深的扫描方式：{}", session.layer_label()),
        );
    } else {
        session.push_message("system", "已经是最深扫描级别，无法继续加深。");
        session.phase = AgentPhase::Decide;
    }
}

pub fn end_session(session: &mut AgentSession) {
    session.phase = AgentPhase::Done;
}
