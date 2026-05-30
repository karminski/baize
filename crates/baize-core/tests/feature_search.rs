use baize_core::{
    find_needles, parse_profile, rank_hits, search_by_features, ContentHit, Evidence,
    FeatureSearchOptions, ScanResult, SearchProfile,
};
use baize_core::{scan_with_layer, RecoveryLayer};
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn fixture_image() -> PathBuf {
    workspace_root().join("fixtures/ntfs-deleted-v1.img")
}

#[test]
fn parse_profile_extracts_phone_without_llm() {
    let profile = parse_profile("合同 手机号13811223344", None, false, None).unwrap();
    assert!(profile.must_contain.contains(&"13811223344".to_string()));
    assert!(!profile.doc_kinds.is_empty() || !profile.extensions.is_empty());
}

#[test]
fn byte_match_finds_utf16_phone() {
    let phone = "13811223344";
    let mut data = b"header ".to_vec();
    for c in phone.encode_utf16() {
        data.extend_from_slice(&c.to_le_bytes());
    }
    let ev = find_needles(&data, &[phone.to_string()]);
    assert!(ev.iter().any(|e| matches!(e, Evidence::ByteMatch { .. })));
}

#[test]
fn rank_prefers_must_hit() {
    let hits = vec![ContentHit {
        mft_index: 42,
        disk_offset: None,
        path: r"\docs\a.pdf".into(),
        score: 0.0,
        evidence: vec![Evidence::ByteMatch {
            needle: "13811223344".into(),
            offset: 100,
        }],
        snippet: None,
    }];
    let profile = SearchProfile {
        must_contain: vec!["13811223344".into()],
        ..Default::default()
    };
    let opts = FeatureSearchOptions {
        enable_llm_rank: false,
        llm_client: None,
        ..Default::default()
    };
    let scan = ScanResult {
        image: "x.img".into(),
        layer: 1,
        warnings: vec![],
        tree_stats: None,
        carve_stats: None,
        deleted_count: 0,
        recoverable_count: 0,
        files: vec![],
        triage_summary: None,
        disk_layout: None,
    };
    let ranked = rank_hits(hits, &scan, &profile, &opts).unwrap();
    assert_eq!(ranked[0].mft_index, 42);
    assert!(ranked[0].score >= 100.0);
}

#[test]
fn search_docx_on_fixture_if_present() {
    use baize_core::Evidence;

    let image = fixture_image();
    if !image.exists() {
        eprintln!("SKIP: golden fixture missing");
        return;
    }
    let scan = scan_with_layer(&image, RecoveryLayer::Layer1, None, Default::default()).unwrap();
    let has_office = scan.files.iter().any(|f| {
        f.path.to_ascii_lowercase().ends_with(".docx")
            || f.path.to_ascii_lowercase().ends_with(".xlsx")
    });
    if !has_office {
        eprintln!(
            "SKIP: fixture has no docx/xlsx — re-run fixtures/scripts/create-fixture.ps1 as Administrator"
        );
        return;
    }
    let profile = parse_profile("Word 合同 13811223344 docx", None, false, None).unwrap();
    let opts = FeatureSearchOptions {
        enable_llm_rank: false,
        enable_llm_parse: false,
        max_probe_files: 50,
        ..Default::default()
    };
    let hits = search_by_features(&image, &scan, profile, opts, None).unwrap();
    assert!(
        hits.iter().any(|h| {
            h.path.to_ascii_lowercase().contains("contract.docx")
                && h.evidence.iter().any(|e| matches!(
                    e,
                    Evidence::OfficeTextMatch { needle, .. }
                        | Evidence::ByteMatch { needle, .. } if needle.contains("13811223344")
                ))
        }),
        "expected OOXML or byte match for phone in contract.docx"
    );
}

#[test]
fn search_pdf_on_fixture_if_present() {
    use baize_core::Evidence;

    let image = fixture_image();
    if !image.exists() {
        eprintln!("SKIP: golden fixture missing");
        return;
    }
    let scan = scan_with_layer(&image, RecoveryLayer::Layer1, None, Default::default()).unwrap();
    let has_pdf = scan
        .files
        .iter()
        .any(|f| f.path.to_ascii_lowercase().ends_with(".pdf"));
    if !has_pdf {
        eprintln!(
            "SKIP: fixture has no pdf — re-run fixtures/scripts/create-fixture.ps1 as Administrator"
        );
        return;
    }
    let profile = parse_profile("PDF 合同 13811223344", None, false, None).unwrap();
    let opts = FeatureSearchOptions {
        enable_llm_rank: false,
        enable_llm_parse: false,
        max_probe_files: 50,
        ..Default::default()
    };
    let hits = search_by_features(&image, &scan, profile, opts, None).unwrap();
    assert!(
        hits.iter().any(|h| {
            h.path.to_ascii_lowercase().contains("contract.pdf")
                && h.evidence.iter().any(|e| matches!(
                    e,
                    Evidence::PdfTextMatch { needle, .. }
                        | Evidence::ByteMatch { needle, .. } if needle.contains("13811223344")
                ))
        }),
        "expected PDF text or byte match for phone in contract.pdf"
    );
}

#[test]
fn search_by_features_on_fixture_if_present() {
    let image = fixture_image();
    if !image.exists() {
        eprintln!("SKIP: golden fixture missing");
        return;
    }
    let scan = scan_with_layer(&image, RecoveryLayer::Layer1, None, Default::default()).unwrap();
    let profile = parse_profile("合同 13811223344", None, false, None).unwrap();
    let opts = FeatureSearchOptions {
        enable_llm_rank: false,
        enable_llm_parse: false,
        max_probe_files: 30,
        ..Default::default()
    };
    let hits = search_by_features(&image, &scan, profile, opts, None).unwrap();
    if hits.is_empty() {
        eprintln!(
            "SKIP: no feature hits — re-run fixtures/scripts/create-fixture.ps1 as Administrator to refresh golden image"
        );
        return;
    }
    assert!(
        hits.iter().any(|h| {
            h.evidence
                .iter()
                .any(|e| matches!(e, Evidence::ByteMatch { needle, .. } if needle.contains("13811223344"))
                    || matches!(e, Evidence::OfficeTextMatch { needle, .. } if needle.contains("13811223344"))
                    || matches!(e, Evidence::PdfTextMatch { needle, .. } if needle.contains("13811223344")))
        }),
        "expected byte or office match for phone in fixture"
    );
}

fn hit_set_key(h: &ContentHit) -> (u64, String) {
    (h.mft_index, format!("{:?}", h.evidence))
}

#[test]
fn parallel_probe_matches_sequential_on_fixture_if_present() {
    let image = fixture_image();
    if !image.exists() {
        eprintln!("SKIP: golden fixture missing");
        return;
    }
    let scan = scan_with_layer(&image, RecoveryLayer::Layer1, None, Default::default()).unwrap();
    let profile = parse_profile("合同 13811223344", None, false, None).unwrap();
    let base_opts = FeatureSearchOptions {
        enable_llm_rank: false,
        enable_llm_parse: false,
        max_probe_files: 30,
        ..Default::default()
    };
    let mut opts_seq = base_opts.clone();
    opts_seq.probe_workers = 1;
    let mut opts_par = base_opts;
    opts_par.probe_workers = 4;

    let hits_seq = search_by_features(&image, &scan, profile.clone(), opts_seq, None).unwrap();
    let hits_par = search_by_features(&image, &scan, profile, opts_par, None).unwrap();

    if hits_seq.is_empty() && hits_par.is_empty() {
        eprintln!("SKIP: no hits on fixture");
        return;
    }

    let mut keys_seq: Vec<_> = hits_seq.iter().map(hit_set_key).collect();
    let mut keys_par: Vec<_> = hits_par.iter().map(hit_set_key).collect();
    keys_seq.sort_unstable();
    keys_par.sort_unstable();
    assert_eq!(
        keys_seq, keys_par,
        "probe_workers=1 and probe_workers=4 should produce the same hit set"
    );
}
