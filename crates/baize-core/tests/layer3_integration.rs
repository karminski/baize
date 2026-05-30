//! Layer 3 integration tests against carved-blob fixture.

use baize_core::{
    recover_carved_blobs, scan_auto, scan_carved_blobs, scan_carved_files, scan_deleted_files,
    LlmRecoverOptions,
};
use baize_ntfs::CarveOptions;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct Layer3Manifest {
    image: String,
    recoverable_blobs: Vec<ExpectedBlob>,
}

#[derive(Debug, Deserialize)]
struct ExpectedBlob {
    file_type: String,
    offset: u64,
    size: u64,
    #[serde(default)]
    sha256: String,
    extension: String,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn image_path() -> PathBuf {
    workspace_root().join("fixtures/ntfs-carve-v1.img")
}

fn manifest_path() -> PathBuf {
    workspace_root().join("fixtures/layer3-manifest.json")
}

fn require_layer3_fixture() -> Option<(PathBuf, Layer3Manifest)> {
    let img = image_path();
    let manifest_file = manifest_path();
    if !img.exists() || !manifest_file.exists() {
        eprintln!("SKIP: Layer 3 fixture missing. Run fixtures/scripts/create-layer3-fixture.ps1");
        return None;
    }
    let manifest: Layer3Manifest =
        serde_json::from_str(&fs::read_to_string(&manifest_file).expect("read manifest"))
            .expect("parse manifest");
    Some((img, manifest))
}

fn sha256_bytes(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

#[test]
fn layer3_scan_finds_embedded_blobs() {
    let Some((img, manifest)) = require_layer3_fixture() else {
        return;
    };

    let scan = scan_carved_blobs(&img).expect("layer3 scan");
    assert_eq!(scan.layer, 3);
    assert!(!scan.warnings.is_empty());
    assert!(scan.carve_stats.is_some());

    let with_hash: Vec<_> = manifest
        .recoverable_blobs
        .iter()
        .filter(|b| !b.sha256.is_empty())
        .collect();
    assert!(scan.recoverable_count >= with_hash.len());

    for expected in with_hash {
        let found = scan
            .files
            .iter()
            .find(|f| f.disk_offset == Some(expected.offset));
        assert!(found.is_some(), "missing blob at 0x{:x}", expected.offset);
        let found = found.unwrap();
        assert_eq!(
            found.file_type.as_deref(),
            Some(expected.file_type.as_str())
        );
        assert!(
            found.quality_score.is_some(),
            "missing quality score at 0x{:x}",
            expected.offset
        );
        assert!(
            found.source.is_some(),
            "missing source at 0x{:x}",
            expected.offset
        );
        if expected.file_type == "text" {
            assert_eq!(found.source.as_deref(), Some("text_like"));
        }
    }
}

#[test]
fn layer3_recover_hashes_match() {
    let Some((img, manifest)) = require_layer3_fixture() else {
        return;
    };

    let temp = tempfile::tempdir().expect("tempdir");
    let llm_off = LlmRecoverOptions::default();
    let result = recover_carved_blobs(&img, temp.path(), None, &llm_off).expect("recover");

    assert_eq!(result.layer, 3);

    for expected in manifest
        .recoverable_blobs
        .iter()
        .filter(|b| !b.sha256.is_empty())
    {
        let recovered = result
            .recovered
            .iter()
            .find(|f| f.disk_offset == Some(expected.offset));
        assert!(
            recovered.is_some(),
            "did not recover offset 0x{:x}",
            expected.offset
        );
        assert_eq!(recovered.unwrap().sha256, expected.sha256);
    }
}

#[test]
fn layer1_and_layer2_empty_on_carve_fixture() {
    let Some((img, _)) = require_layer3_fixture() else {
        return;
    };

    assert!(
        scan_deleted_files(&img).is_err()
            || scan_deleted_files(&img).unwrap().recoverable_count == 0
    );
    assert!(
        scan_carved_files(&img).is_err() || scan_carved_files(&img).unwrap().recoverable_count == 0
    );
}

#[test]
fn auto_mode_uses_layer3_on_wiped_image() {
    let Some((img, manifest)) = require_layer3_fixture() else {
        return;
    };

    let scan = scan_auto(&img, None, None, CarveOptions::default()).expect("auto scan");
    assert_eq!(scan.layer, 3);
    let with_hash = manifest
        .recoverable_blobs
        .iter()
        .filter(|b| !b.sha256.is_empty())
        .count();
    assert!(scan.recoverable_count >= with_hash);
}

#[test]
fn layer3_recovers_without_llm_by_default() {
    let Some((img, _)) = require_layer3_fixture() else {
        return;
    };

    let temp = tempfile::tempdir().expect("tempdir");
    let result = recover_carved_blobs(&img, temp.path(), None, &LlmRecoverOptions::default())
        .expect("recover");
    assert!(result.llm_report_path.is_none());
    assert!(result
        .recovered
        .iter()
        .all(|f| f.output_path.contains("carved")));
}
