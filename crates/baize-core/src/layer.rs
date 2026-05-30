use crate::dedupe::{apply_dedupe, merge_recover_results};
use crate::layer2::{
    recover_carved_files_with_options, scan_carved_files_with_options,
    scan_carved_files_with_progress,
};
use crate::layer3::{recover_carved_blobs_with_progress, scan_carved_blobs_with_progress};
use crate::source::ensure_source_accessible;
use crate::triage::{build_triage_plan, layers_to_try};
use crate::types::{LlmRecoverOptions, RecoveryLayer, ScanResult, TriageOptions};
use crate::{recover_files, ScanProgress, Result};
use baize_ntfs::CarveOptions;
use std::path::Path;

pub fn scan_with_layer(
    image_path: impl AsRef<Path>,
    layer: RecoveryLayer,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<ScanResult> {
    match layer {
        RecoveryLayer::Layer1 => scan_layer1(image_path, progress),
        RecoveryLayer::Layer2 => {
            scan_carved_files_with_progress(image_path, carve_options, progress)
        }
        RecoveryLayer::Layer3 => scan_carved_blobs_with_progress(image_path, progress),
    }
}

pub fn recover_with_layer(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    layer: RecoveryLayer,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<crate::types::RecoverResult> {
    let image_path = image_path.as_ref();
    let mut result = match layer {
        RecoveryLayer::Layer1 => recover_files(image_path, output_dir, mft_ids, progress)?,
        RecoveryLayer::Layer2 => recover_carved_files_with_options(
            image_path,
            output_dir,
            mft_ids,
            None,
            llm,
            carve_options,
            progress,
        )?,
        RecoveryLayer::Layer3 => {
            recover_carved_blobs_with_progress(image_path, output_dir, mft_ids, llm, progress)?
        }
    };
    if llm.enable_dedupe {
        apply_dedupe(&mut result);
    }
    if llm.enable_triage {
        attach_triage_summary(&mut result, image_path, llm)?;
    }
    Ok(result)
}

pub fn scan_auto(
    image_path: impl AsRef<Path>,
    triage: Option<&TriageOptions>,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    if triage.map(|t| t.enabled).unwrap_or(false) {
        return scan_auto_with_triage(image_path, triage.unwrap(), progress, carve_options);
    }
    legacy_scan_auto(image_path, progress, carve_options)
}

pub fn recover_auto(
    image_path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<crate::types::RecoverResult> {
    let image_path = image_path.as_ref();
    let output_dir = output_dir.as_ref();
    if llm.enable_auto_merge {
        return recover_auto_merged(image_path, output_dir, mft_ids, llm, progress, carve_options);
    }
    if llm.enable_triage {
        return recover_auto_with_triage(
            image_path,
            output_dir,
            mft_ids,
            llm,
            progress,
            carve_options,
        );
    }
    legacy_recover_auto(image_path, output_dir, mft_ids, llm, progress, carve_options)
}

fn scan_auto_with_triage(
    image_path: &Path,
    triage: &TriageOptions,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<ScanResult> {
    let plan = build_triage_plan(image_path, triage)?;
    let mut last = scan_with_layer(
        image_path,
        plan.recommended_layer,
        progress,
        carve_options,
    )?;
    last.triage_summary = Some(plan.to_summary(None));
    if last.recoverable_count > 0 {
        return Ok(last);
    }

    for layer in plan.fallback_layers.clone() {
        if let Ok(result) = scan_with_layer(image_path, layer, progress, carve_options) {
            if result.recoverable_count > 0 {
                let mut result = result;
                result.triage_summary = Some(plan.to_summary(None));
                return Ok(result);
            }
            last = result;
        }
    }
    last.triage_summary = Some(plan.to_summary(None));
    Ok(last)
}

fn recover_auto_with_triage(
    image_path: &Path,
    output_dir: &Path,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<crate::types::RecoverResult> {
    let triage = llm.triage_options();
    let plan = build_triage_plan(image_path, &triage)?;
    let llm_policy_applied = llm.enabled.then_some(true);

    for layer in layers_to_try(&plan) {
        let mut result = recover_with_layer(
            image_path,
            output_dir,
            layer,
            mft_ids,
            llm,
            progress,
            carve_options,
        )?;
        result.triage_summary = Some(plan.to_summary(llm_policy_applied));
        if !result.recovered.is_empty() {
            return Ok(result);
        }
    }

    let mut result = recover_with_layer(
        image_path,
        output_dir,
        plan.recommended_layer,
        mft_ids,
        llm,
        progress,
        carve_options,
    )?;
    result.triage_summary = Some(plan.to_summary(llm_policy_applied));
    Ok(result)
}

fn legacy_scan_auto(
    image_path: &Path,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<ScanResult> {
    if let Ok(result) = scan_layer1(image_path, None) {
        if result.recoverable_count > 0 {
            return Ok(result);
        }
    }
    if let Ok(result) = scan_carved_files_with_options(image_path, carve_options) {
        if result.recoverable_count > 0 {
            return Ok(result);
        }
    }
    scan_carved_blobs_with_progress(image_path, progress)
}

fn legacy_recover_auto(
    image_path: &Path,
    output_dir: &Path,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<crate::types::RecoverResult> {
    if let Ok(result) = scan_layer1(image_path, None) {
        if result.recoverable_count > 0 {
            let mut result = recover_files(image_path, output_dir, mft_ids, progress)?;
            if llm.enable_dedupe {
                apply_dedupe(&mut result);
            }
            return Ok(result);
        }
    }
    if let Ok(result) = scan_carved_files_with_options(image_path, carve_options) {
        if result.recoverable_count > 0 {
            let mut result = recover_carved_files_with_options(
                image_path,
                output_dir,
                mft_ids,
                None,
                llm,
                carve_options,
                progress,
            )?;
            if llm.enable_dedupe {
                apply_dedupe(&mut result);
            }
            return Ok(result);
        }
    }
    let mut result =
        recover_carved_blobs_with_progress(image_path, output_dir, mft_ids, llm, progress)?;
    if llm.enable_dedupe {
        apply_dedupe(&mut result);
    }
    Ok(result)
}

fn recover_auto_merged(
    image_path: &Path,
    output_dir: &Path,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
) -> Result<crate::types::RecoverResult> {
    let mut triage_summary = None;
    if llm.enable_triage {
        if let Ok(plan) = build_triage_plan(image_path, &llm.triage_options()) {
            triage_summary = Some(plan.to_summary(llm.enabled.then_some(true)));
            let mut results = Vec::new();
            for layer in layers_to_try(&plan) {
                push_layer_recover(
                    image_path,
                    output_dir,
                    mft_ids,
                    llm,
                    layer,
                    progress,
                    carve_options,
                    &mut results,
                );
            }
            if results.is_empty() {
                let mut result = recover_carved_blobs_with_progress(
                    image_path, output_dir, mft_ids, llm, progress,
                )?;
                result.triage_summary = triage_summary;
                return Ok(result);
            }
            let mut merged = merge_recover_results(
                image_path.display().to_string(),
                output_dir.display().to_string(),
                results,
            );
            merged.triage_summary = triage_summary;
            return Ok(merged);
        }
    }

    let mut results = Vec::new();
    let layer1_dir = output_dir.join("layer1");
    let layer2_dir = output_dir.join("layer2");
    let layer3_dir = output_dir.join("layer3");

    if let Ok(scan) = scan_layer1(image_path, None) {
        if scan.recoverable_count > 0 {
            if let Ok(result) = recover_files(image_path, &layer1_dir, mft_ids, progress) {
                results.push(result);
            }
        }
    }
    if let Ok(scan) = scan_carved_files_with_options(image_path, carve_options) {
        if scan.recoverable_count > 0 {
            if let Ok(result) = recover_carved_files_with_options(
                image_path,
                &layer2_dir,
                mft_ids,
                None,
                llm,
                carve_options,
                progress,
            ) {
                results.push(result);
            }
        }
    }
    if let Ok(result) =
        recover_carved_blobs_with_progress(image_path, &layer3_dir, mft_ids, llm, progress)
    {
        if !result.recovered.is_empty() {
            results.push(result);
        }
    }

    if results.is_empty() {
        let mut result =
            recover_carved_blobs_with_progress(image_path, output_dir, mft_ids, llm, progress)?;
        result.triage_summary = triage_summary;
        return Ok(result);
    }

    let mut merged = merge_recover_results(
        image_path.display().to_string(),
        output_dir.display().to_string(),
        results,
    );
    merged.triage_summary = triage_summary;
    Ok(merged)
}

fn push_layer_recover(
    image_path: &Path,
    output_dir: &Path,
    mft_ids: Option<&[u64]>,
    llm: &LlmRecoverOptions,
    layer: RecoveryLayer,
    progress: Option<&dyn ScanProgress>,
    carve_options: CarveOptions,
    results: &mut Vec<crate::types::RecoverResult>,
) {
    match layer {
        RecoveryLayer::Layer1 => {
            if let Ok(scan) = scan_layer1(image_path, None) {
                if scan.recoverable_count > 0 {
                    if let Ok(result) =
                        recover_files(image_path, &output_dir.join("layer1"), mft_ids, progress)
                    {
                        results.push(result);
                    }
                }
            }
        }
        RecoveryLayer::Layer2 => {
            if let Ok(scan) = scan_carved_files_with_options(image_path, carve_options) {
                if scan.recoverable_count > 0 {
                    if let Ok(result) = recover_carved_files_with_options(
                        image_path,
                        &output_dir.join("layer2"),
                        mft_ids,
                        None,
                        llm,
                        carve_options,
                        progress,
                    ) {
                        results.push(result);
                    }
                }
            }
        }
        RecoveryLayer::Layer3 => {
            if let Ok(result) = recover_carved_blobs_with_progress(
                image_path,
                &output_dir.join("layer3"),
                mft_ids,
                llm,
                progress,
            ) {
                if !result.recovered.is_empty() {
                    results.push(result);
                }
            }
        }
    }
}

fn attach_triage_summary(
    result: &mut crate::types::RecoverResult,
    image_path: &Path,
    llm: &LlmRecoverOptions,
) -> Result<()> {
    let plan = build_triage_plan(image_path, &llm.triage_options())?;
    result.triage_summary = Some(plan.to_summary(llm.enabled.then_some(true)));
    Ok(())
}

fn scan_layer1(
    image_path: impl AsRef<Path>,
    progress: Option<&dyn ScanProgress>,
) -> Result<ScanResult> {
    let image_path = image_path.as_ref();
    ensure_source_accessible(image_path)?;

    let mut volume = baize_ntfs::NtfsVolume::open_image_with_progress(image_path, progress)?;
    let deleted = volume.scan_deleted_with_progress(progress)?;

    use crate::types::{is_recoverable_layer1, recoverability_reason_layer1, DeletedFileInfo};

    let files: Vec<DeletedFileInfo> = deleted
        .into_iter()
        .map(|entry| DeletedFileInfo {
            mft_index: entry.mft_index,
            disk_offset: None,
            path: entry.path,
            file_name: entry.file_name,
            size: entry.size,
            recoverable: is_recoverable_layer1(entry.recoverability),
            reason: recoverability_reason_layer1(entry.recoverability),
            modified: entry.modified,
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
        })
        .collect();

    let recoverable_count = files.iter().filter(|f| f.recoverable).count();

    Ok(ScanResult {
        image: image_path.display().to_string(),
        layer: 1,
        warnings: Vec::new(),
        tree_stats: None,
        carve_stats: None,
        deleted_count: files.len(),
        recoverable_count,
        files,
        triage_summary: None,
        disk_layout: None,
    })
}
