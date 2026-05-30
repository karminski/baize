//! Integration tests against the golden NTFS fixture.
//!
//! Run `fixtures/scripts/create-fixture.ps1` (Windows, admin) if the image is missing.

use baize_core::{recover_files, scan_deleted_files};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct Manifest {
    #[allow(dead_code)]
    version: u32,
    #[allow(dead_code)]
    image: String,
    image_sha256: String,
    deleted_files: Vec<ManifestFile>,
    active_files: Vec<ActiveFile>,
}

#[derive(Debug, Deserialize)]
struct ManifestFile {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct ActiveFile {
    path: String,
    must_not_recover: bool,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn fixture_dir() -> PathBuf {
    workspace_root().join("fixtures")
}

fn image_path() -> PathBuf {
    fixture_dir().join("ntfs-deleted-v1.img")
}

fn manifest_path() -> PathBuf {
    fixture_dir().join("manifest.json")
}

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).expect("read file for hash");
    hex::encode(Sha256::digest(bytes))
}

fn require_fixture() -> Option<(PathBuf, Manifest)> {
    let img = image_path();
    let manifest_file = manifest_path();
    if !img.exists() || !manifest_file.exists() {
        eprintln!(
            "SKIP: golden fixture missing. Run fixtures/scripts/create-fixture.ps1 as Administrator."
        );
        eprintln!("  expected image: {}", img.display());
        return None;
    }
    let manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(&manifest_file).expect("read manifest"))
            .expect("parse manifest");
    Some((img, manifest))
}

#[test]
fn golden_image_matches_manifest_hash() {
    let Some((img, manifest)) = require_fixture() else {
        return;
    };
    let hash = sha256_file(&img);
    assert_eq!(
        hash, manifest.image_sha256,
        "golden image hash mismatch; regenerate fixture"
    );
}

#[test]
fn scan_finds_deleted_files() {
    let Some((img, manifest)) = require_fixture() else {
        return;
    };

    let scan = scan_deleted_files(&img).expect("scan");
    let recoverable: Vec<_> = scan.files.iter().filter(|f| f.recoverable).collect();

    assert_eq!(
        recoverable.len(),
        manifest.deleted_files.len(),
        "recoverable count mismatch: {:?}",
        scan.files
    );

    for expected in &manifest.deleted_files {
        let found = recoverable
            .iter()
            .find(|f| f.path.ends_with(expected.path.trim_start_matches('\\')));
        assert!(
            found.is_some(),
            "missing deleted file {} in scan results",
            expected.path
        );
        let found = found.unwrap();
        assert_eq!(
            found.size, expected.size,
            "size mismatch for {}",
            expected.path
        );
    }
}

#[test]
fn active_files_not_listed_as_deleted() {
    let Some((img, manifest)) = require_fixture() else {
        return;
    };

    let scan = scan_deleted_files(&img).expect("scan");

    for active in manifest.active_files.iter().filter(|f| f.must_not_recover) {
        let leaked = scan
            .files
            .iter()
            .any(|f| f.recoverable && f.path.ends_with(active.path.trim_start_matches('\\')));
        assert!(
            !leaked,
            "active file {} should not appear as recoverable",
            active.path
        );
    }
}

#[test]
fn recover_matches_manifest_hashes() {
    let Some((img, manifest)) = require_fixture() else {
        return;
    };

    let temp = tempfile::tempdir().expect("tempdir");
    let result = recover_files(&img, temp.path(), None, None).expect("recover");

    assert_eq!(result.recovered.len(), manifest.deleted_files.len());

    for expected in &manifest.deleted_files {
        let recovered = result
            .recovered
            .iter()
            .find(|f| f.path.ends_with(expected.path.trim_start_matches('\\')));
        assert!(recovered.is_some(), "did not recover {}", expected.path);
        let recovered = recovered.unwrap();
        assert_eq!(recovered.sha256, expected.sha256);
        assert_eq!(recovered.size, expected.size);
    }
}
