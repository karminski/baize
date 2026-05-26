//! Carve smoke test against Layer 1 fixture.

use baize_ntfs::CarvedVolume;
use std::path::PathBuf;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join(name)
}

#[test]
fn carve_finds_records_in_layer1_fixture() {
    let path = fixture_path("ntfs-deleted-v1.img");
    if !path.exists() {
        eprintln!("skip: fixture missing");
        return;
    }

    let volume = CarvedVolume::open_carve(&path).expect("open carve");
    let (files, stats, _) = volume.scan_files().expect("scan");
    eprintln!(
        "carved total={} files={} high={} partial={} flat={}",
        volume.record_count(),
        files.len(),
        stats.high,
        stats.partial,
        stats.flat
    );
    assert!(
        files.len() >= 3,
        "expected at least 3 carved files, got {}",
        files.len()
    );
}
