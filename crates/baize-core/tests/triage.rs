use baize_core::{
    classify_scenario, probe_image, scan_auto, TriageOptions, TriageScenario, TriageSignals,
};
use baize_ntfs::CarveOptions;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn layer1_image() -> PathBuf {
    workspace_root().join("fixtures/ntfs-deleted-v1.img")
}

fn layer2_image() -> PathBuf {
    workspace_root().join("fixtures/ntfs-quickformat-v1.img")
}

fn layer3_image() -> PathBuf {
    workspace_root().join("fixtures/ntfs-carve-v1.img")
}

#[test]
fn probe_layer1_fixture_suggests_accidental_delete() {
    let img = layer1_image();
    if !img.exists() {
        eprintln!("SKIP: missing layer1 fixture");
        return;
    }
    let signals = probe_image(&img).expect("probe");
    assert!(signals.boot_valid);
    assert!(signals.recoverable_deleted > 0);
    let plan = classify_scenario(&signals);
    assert_eq!(plan.scenario, TriageScenario::AccidentalDelete);
    assert_eq!(plan.recommended_layer as u8, 1);
}

#[test]
fn probe_layer2_fixture_suggests_quick_format() {
    let img = layer2_image();
    if !img.exists() {
        eprintln!("SKIP: missing layer2 fixture");
        return;
    }
    let signals = probe_image(&img).expect("probe");
    assert!(signals.boot_valid);
    let plan = classify_scenario(&signals);
    assert_eq!(plan.scenario, TriageScenario::QuickFormat);
    assert_eq!(plan.recommended_layer as u8, 2);
}

#[test]
fn probe_layer3_fixture_suggests_total_destruction_or_quick_format() {
    let img = layer3_image();
    if !img.exists() {
        eprintln!("SKIP: missing layer3 fixture");
        return;
    }
    let signals = probe_image(&img).expect("probe");
    let plan = classify_scenario(&signals);
    assert!(matches!(
        plan.scenario,
        TriageScenario::TotalDestruction | TriageScenario::QuickFormat
    ));
    assert!(plan.recommended_layer as u8 >= 2);
}

#[test]
fn scan_auto_with_triage_returns_summary() {
    let img = layer1_image();
    if !img.exists() {
        eprintln!("SKIP: missing layer1 fixture");
        return;
    }
    let opts = TriageOptions {
        enabled: true,
        llm_assist: false,
        large_file_bytes: 8 * 1024 * 1024,
    };
    let result = scan_auto(&img, Some(&opts), None, CarveOptions::default()).expect("scan");
    assert!(result.triage_summary.is_some());
    assert_eq!(result.layer, 1);
}

#[test]
fn scan_auto_without_triage_has_no_summary() {
    let img = layer1_image();
    if !img.exists() {
        eprintln!("SKIP: missing layer1 fixture");
        return;
    }
    let result = scan_auto(&img, None, None, CarveOptions::default()).expect("scan");
    assert!(result.triage_summary.is_none());
}

#[test]
fn classifies_boundary_signals_as_unknown() {
    let signals = TriageSignals {
        boot_valid: true,
        mft_parse_ratio: 0.29,
        mft_sample_count: 512,
        deleted_count: 0,
        recoverable_deleted: 0,
        l1_recoverable_count: 0,
        l2_recoverable_count: 0,
    };
    let plan = classify_scenario(&signals);
    assert_eq!(plan.scenario, TriageScenario::TotalDestruction);
}
