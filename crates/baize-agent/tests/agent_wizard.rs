use baize_agent::{
    build_scan_digest, execute_tool, filter_candidates, AgentPhase, AgentSession, IntentMode,
    PhaseToolRegistry, ToolAction,
};
use baize_core::{DeletedFileInfo, ScanResult};

#[test]
fn phase_registry_only_exposes_phase_tools() {
    let reg = PhaseToolRegistry::new();
    let intent_tools = reg.tools_for_phase(AgentPhase::Intent);
    assert_eq!(intent_tools.len(), 3);
    let names: Vec<_> = intent_tools.iter().map(|t| t.function.name.as_str()).collect();
    assert!(names.contains(&"capture_intent"));
    assert!(names.contains(&"capture_search_clues"));

    let scanning = reg.tools_for_phase(AgentPhase::Scanning);
    assert!(scanning.is_empty());

    let pick = reg.tools_for_phase(AgentPhase::PickTarget);
    assert_eq!(pick.len(), 3);
}

#[test]
fn capture_intent_advances_phase() {
    let mut session = AgentSession::new("/tmp/out".into(), 1, None);
    session.phase = AgentPhase::Intent;
    let out = execute_tool(
        &mut session,
        "capture_intent",
        r#"{"intent":"photos"}"#,
    )
    .unwrap();
    assert!(out.result_json.contains("photos"));
    assert_eq!(session.phase, AgentPhase::PickTarget);
}

#[test]
fn capture_search_clues_sets_profile_and_mode() {
    let mut session = AgentSession::new("/tmp/out".into(), 1, None);
    session.phase = AgentPhase::Intent;
    let out = execute_tool(
        &mut session,
        "capture_search_clues",
        r#"{"clues":"合同 13811223344"}"#,
    )
    .unwrap();
    assert!(out.result_json.contains("13811223344"));
    assert_eq!(session.intent_mode, Some(IntentMode::FeatureSearch));
    assert!(session.search_profile.is_some());
}

#[test]
fn search_by_features_schedules_background_search() {
    let mut session = AgentSession::new("/tmp/out".into(), 1, None);
    session.phase = AgentPhase::FeatureSearch;
    session.target_open_path = Some("fixtures/ntfs-deleted-v1.img".into());
    session.search_profile = Some(baize_core::SearchProfile {
        must_contain: vec!["13811223344".into()],
        ..Default::default()
    });
    session.last_scan = Some(ScanResult {
        image: "test.img".into(),
        layer: 1,
        warnings: vec![],
        tree_stats: None,
        carve_stats: None,
        deleted_count: 0,
        recoverable_count: 0,
        files: vec![],
        triage_summary: None,
        disk_layout: None,
    });
    let out = execute_tool(&mut session, "search_by_features", "{}").unwrap();
    assert!(matches!(out.action, ToolAction::StartFeatureSearch));
}

#[test]
fn digest_and_filter_from_scan_result() {
    let result = ScanResult {
        image: "test.img".into(),
        layer: 1,
        warnings: vec![],
        tree_stats: None,
        carve_stats: None,
        deleted_count: 2,
        recoverable_count: 2,
        files: vec![
            DeletedFileInfo {
                mft_index: 42,
                disk_offset: None,
                path: "\\photos\\vacation.jpg".into(),
                file_name: "vacation.jpg".into(),
                size: 1024,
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
            },
            DeletedFileInfo {
                mft_index: 43,
                disk_offset: None,
                path: "\\docs\\report.docx".into(),
                file_name: "report.docx".into(),
                size: 2048,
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
            },
        ],
        triage_summary: None,
        disk_layout: None,
    };
    let digest = build_scan_digest(&result);
    assert_eq!(digest.recoverable_count, 2);
    let hits = filter_candidates(&result, "photo");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].path.contains("vacation"));
}
