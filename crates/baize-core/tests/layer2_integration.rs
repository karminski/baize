//! Layer 2 integration tests against quick-formatted NTFS fixture.

use baize_core::{
    recover_carved_files, scan_auto, scan_carved_files, scan_carved_files_with_options,
    scan_deleted_files, LlmRecoverOptions,
};
use baize_ntfs::CarveOptions;
use baize_ntfs::PathConfidence;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct Layer2Manifest {
    version: u32,
    image: String,
    image_sha256: String,
    recoverable_files: Vec<ExpectedFile>,
    must_not_recover: Vec<MustNotRecover>,
}

#[derive(Debug, Deserialize)]
struct ExpectedFile {
    path: String,
    size: u64,
    sha256: String,
    path_confidence: String,
}

#[derive(Debug, Deserialize)]
struct MustNotRecover {
    path: String,
    reason: String,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn image_path() -> PathBuf {
    workspace_root().join("fixtures/ntfs-quickformat-v1.img")
}

fn manifest_path() -> PathBuf {
    workspace_root().join("fixtures/layer2-manifest.json")
}

fn require_layer2_fixture() -> Option<(PathBuf, Layer2Manifest)> {
    let img = image_path();
    let manifest_file = manifest_path();
    if !img.exists() || !manifest_file.exists() {
        eprintln!(
            "SKIP: Layer 2 fixture missing. Run fixtures/scripts/create-layer2-fixture.sh as root in WSL."
        );
        return None;
    }
    let manifest: Layer2Manifest =
        serde_json::from_str(&fs::read_to_string(&manifest_file).expect("read manifest"))
            .expect("parse manifest");
    Some((img, manifest))
}

fn sha256_bytes(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn path_matches(actual: &str, expected: &str) -> bool {
    let a = actual.trim_start_matches('\\').replace('\\', "/");
    let e = expected.trim_start_matches('\\').replace('\\', "/");
    a.ends_with(&e) || a == e
}

#[test]
fn layer2_scan_finds_pre_format_files() {
    let Some((img, manifest)) = require_layer2_fixture() else {
        return;
    };

    let scan = scan_carved_files(&img).expect("layer2 scan");
    assert_eq!(scan.layer, 2);
    assert!(!scan.warnings.is_empty());
    assert!(scan.tree_stats.is_some());

    assert_eq!(scan.recoverable_count, manifest.recoverable_files.len());

    for expected in &manifest.recoverable_files {
        let found = scan
            .files
            .iter()
            .find(|f| path_matches(&f.path, &expected.path));
        assert!(found.is_some(), "missing {} in scan", expected.path);
        let found = found.unwrap();
        assert_eq!(found.size, expected.size);
        assert!(found.recoverable);
    }
}

#[test]
fn layer2_parallel_scan_matches_single_thread() {
    let Some((img, manifest)) = require_layer2_fixture() else {
        return;
    };

    let single = scan_carved_files(&img).expect("single-thread scan");
    let parallel = scan_carved_files_with_options(
        &img,
        CarveOptions {
            workers: 4,
            ..CarveOptions::default()
        },
    )
    .expect("parallel scan");

    assert_eq!(single.recoverable_count, parallel.recoverable_count);
    assert_eq!(single.recoverable_count, manifest.recoverable_files.len());
}

#[test]
fn layer2_excludes_post_format_files() {
    let Some((img, manifest)) = require_layer2_fixture() else {
        return;
    };

    let scan = scan_carved_files(&img).expect("layer2 scan");

    for blocked in &manifest.must_not_recover {
        let leaked = scan
            .files
            .iter()
            .any(|f| path_matches(&f.path, &blocked.path));
        assert!(
            !leaked,
            "post-format file {} should not be recovered ({})",
            blocked.path, blocked.reason
        );
    }
}

#[test]
fn layer2_recover_hashes_match() {
    let Some((img, manifest)) = require_layer2_fixture() else {
        return;
    };

    let temp = tempfile::tempdir().expect("tempdir");
    let result = recover_carved_files(&img, temp.path(), None, None, &LlmRecoverOptions::default())
        .expect("recover");

    assert_eq!(result.layer, 2);
    assert_eq!(result.recovered.len(), manifest.recoverable_files.len());

    for expected in &manifest.recoverable_files {
        let recovered = result
            .recovered
            .iter()
            .find(|f| path_matches(&f.path, &expected.path));
        assert!(recovered.is_some(), "did not recover {}", expected.path);
        assert_eq!(recovered.unwrap().sha256, expected.sha256);
    }
}

#[test]
fn layer1_fails_layer2_finds_on_quickformat() {
    let Some((img, manifest)) = require_layer2_fixture() else {
        return;
    };

    let l1 = scan_deleted_files(&img).expect("layer1 scan");
    assert_eq!(l1.recoverable_count, 0);

    let l2 = scan_carved_files(&img).expect("layer2 scan");
    assert!(l2.recoverable_count >= manifest.recoverable_files.len());
}

#[test]
fn auto_mode_uses_layer2_on_quickformat() {
    let Some((img, manifest)) = require_layer2_fixture() else {
        return;
    };

    let scan = scan_auto(&img, None, None, CarveOptions::default()).expect("auto scan");
    assert_eq!(scan.layer, 2);
    assert!(scan.recoverable_count >= manifest.recoverable_files.len());
}

#[test]
fn layer2_path_confidence_mostly_high() {
    let Some((img, _manifest)) = require_layer2_fixture() else {
        return;
    };

    let scan = scan_carved_files(&img).expect("layer2 scan");
    let high = scan
        .files
        .iter()
        .filter(|f| f.path_confidence == Some(PathConfidence::High))
        .count();
    assert!(
        high >= 3,
        "expected mostly high confidence paths, got high={high} total={}",
        scan.files.len()
    );
}
