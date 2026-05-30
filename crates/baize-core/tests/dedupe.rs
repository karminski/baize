use baize_core::{apply_dedupe, RecoverResult, RecoveredFile};
use baize_ntfs::PathConfidence;

fn recovered(
    layer: u8,
    sha: &str,
    confidence: Option<PathConfidence>,
    quality: Option<u8>,
) -> RecoveredFile {
    RecoveredFile {
        mft_index: layer as u64,
        disk_offset: Some(layer as u64 * 4096),
        path: format!("\\candidate_{layer}.txt"),
        output_path: format!("out/candidate_{layer}.txt"),
        size: 42,
        sha256: sha.into(),
        path_confidence: confidence,
        output_layout: None,
        file_type: Some("text".into()),
        corrected_file_type: None,
        corrected_extension: None,
        quality_score: quality,
        quality_reason: None,
        source: None,
        llm_summary: None,
        llm_suggested_path: None,
        llm_path_confidence: None,
        llm_path_reason: None,
        source_layer: Some(layer),
        duplicate_of: None,
        selected_as_best: None,
        selection_reason: None,
    }
}

#[test]
fn dedupe_marks_best_copy_without_removing_outputs() {
    let mut result = RecoverResult {
        image: "image.img".into(),
        output_dir: "out".into(),
        layer: 0,
        warnings: Vec::new(),
        tree_recovered: 2,
        flat_recovered: 0,
        recovered: vec![
            recovered(3, "same", None, Some(90)),
            recovered(2, "same", Some(PathConfidence::High), Some(80)),
        ],
        skipped: Vec::new(),
        llm_report_path: None,
        llm_renamed: None,
        llm_repaired: None,
        dedupe_summary: None,
        triage_summary: None,
    };

    apply_dedupe(&mut result);
    let summary = result.dedupe_summary.unwrap();
    assert_eq!(summary.total_candidates, 2);
    assert_eq!(summary.duplicate_groups, 1);
    assert_eq!(summary.selected_count, 1);
    assert_eq!(result.recovered[1].selected_as_best, Some(true));
    assert!(result.recovered[0].duplicate_of.is_some());
}
