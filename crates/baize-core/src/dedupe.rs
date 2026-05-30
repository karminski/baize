use crate::types::{DedupeSummary, RecoverResult, RecoveredFile};
use baize_ntfs::PathConfidence;
use std::collections::HashMap;

pub fn apply_dedupe(result: &mut RecoverResult) {
    let groups = duplicate_groups(&result.recovered);
    let mut duplicate_group_count = 0usize;

    for group in groups {
        if group.len() < 2 {
            continue;
        }
        duplicate_group_count += 1;
        let best = *group
            .iter()
            .max_by_key(|&&idx| candidate_score(&result.recovered[idx]))
            .expect("non-empty group");
        let best_key = candidate_key(&result.recovered[best]);

        for &idx in &group {
            let file = &mut result.recovered[idx];
            if idx == best {
                file.selected_as_best = Some(true);
                file.selection_reason = Some("best score in duplicate group".into());
            } else {
                file.selected_as_best = Some(false);
                file.duplicate_of = Some(best_key.clone());
                file.selection_reason =
                    Some("duplicate of higher quality recovered candidate".into());
            }
        }
    }

    let selected_count = result
        .recovered
        .iter()
        .filter(|f| f.selected_as_best.unwrap_or(true))
        .count();
    result.dedupe_summary = Some(DedupeSummary {
        total_candidates: result.recovered.len(),
        duplicate_groups: duplicate_group_count,
        selected_count,
    });
}

pub fn merge_recover_results(
    image: String,
    output_dir: String,
    mut results: Vec<RecoverResult>,
) -> RecoverResult {
    let mut warnings = Vec::new();
    let mut recovered = Vec::new();
    let mut skipped = Vec::new();
    let mut llm_report_path = None;
    let mut llm_renamed = 0usize;
    let mut llm_repaired = 0usize;

    for result in results.drain(..) {
        warnings.extend(result.warnings);
        skipped.extend(result.skipped);
        if llm_report_path.is_none() {
            llm_report_path = result.llm_report_path;
        }
        llm_renamed += result.llm_renamed.unwrap_or(0);
        llm_repaired += result.llm_repaired.unwrap_or(0);
        recovered.extend(result.recovered);
    }

    let mut merged = RecoverResult {
        image,
        output_dir,
        layer: 0,
        warnings,
        tree_recovered: recovered.len(),
        flat_recovered: 0,
        recovered,
        skipped,
        llm_report_path,
        llm_renamed: (llm_renamed > 0).then_some(llm_renamed),
        llm_repaired: (llm_repaired > 0).then_some(llm_repaired),
        dedupe_summary: None,
        triage_summary: None,
    };
    apply_dedupe(&mut merged);
    merged
}

fn duplicate_groups(files: &[RecoveredFile]) -> Vec<Vec<usize>> {
    let mut exact: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, file) in files.iter().enumerate() {
        exact
            .entry(format!("sha:{}", file.sha256))
            .or_default()
            .push(idx);
    }

    let mut groups: Vec<Vec<usize>> = exact.into_values().filter(|g| g.len() > 1).collect();
    let mut grouped = vec![false; files.len()];
    for group in &groups {
        for &idx in group {
            grouped[idx] = true;
        }
    }

    for i in 0..files.len() {
        if grouped[i] {
            continue;
        }
        let mut group = vec![i];
        for j in i + 1..files.len() {
            if grouped[j] {
                continue;
            }
            if weak_duplicate(&files[i], &files[j]) {
                group.push(j);
                grouped[j] = true;
            }
        }
        if group.len() > 1 {
            grouped[i] = true;
            groups.push(group);
        }
    }
    groups
}

fn weak_duplicate(a: &RecoveredFile, b: &RecoveredFile) -> bool {
    if a.size != b.size {
        return false;
    }
    let a_type = a
        .corrected_file_type
        .as_ref()
        .or(a.file_type.as_ref())
        .map(String::as_str);
    let b_type = b
        .corrected_file_type
        .as_ref()
        .or(b.file_type.as_ref())
        .map(String::as_str);
    if a_type.is_some() && b_type.is_some() && a_type != b_type {
        return false;
    }
    match (a.disk_offset, b.disk_offset) {
        (Some(a_off), Some(b_off)) => a_off.abs_diff(b_off) <= 4096,
        _ => false,
    }
}

fn candidate_score(file: &RecoveredFile) -> i64 {
    let mut score = 0i64;
    score += file.quality_score.unwrap_or(50) as i64;
    score += match file.path_confidence {
        Some(PathConfidence::High) => 35,
        Some(PathConfidence::Partial) => 15,
        Some(PathConfidence::Flat) | None => 0,
    };
    score += match file.source_layer {
        Some(1) => 30,
        Some(2) => 20,
        Some(3) => 10,
        _ => 0,
    };
    if file.output_path.contains("carved") {
        score += 5;
    }
    if file.size > 0 {
        score += (file.size.min(1024 * 1024) / 4096) as i64;
    }
    score
}

fn candidate_key(file: &RecoveredFile) -> String {
    if let Some(layer) = file.source_layer {
        format!("layer{layer}:{}", file.sha256)
    } else {
        file.sha256.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(
        layer: u8,
        sha: &str,
        confidence: Option<PathConfidence>,
        quality: Option<u8>,
    ) -> RecoveredFile {
        RecoveredFile {
            mft_index: layer as u64,
            disk_offset: Some(layer as u64 * 4096),
            path: format!("\\f{layer}.txt"),
            output_path: format!("out/f{layer}.txt"),
            size: 10,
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
    fn selects_high_confidence_duplicate_as_best() {
        let mut result = RecoverResult {
            image: "img".into(),
            output_dir: "out".into(),
            layer: 0,
            warnings: Vec::new(),
            tree_recovered: 2,
            flat_recovered: 0,
            recovered: vec![
                file(3, "same", None, Some(90)),
                file(2, "same", Some(PathConfidence::High), Some(80)),
            ],
            skipped: Vec::new(),
            llm_report_path: None,
            llm_renamed: None,
            llm_repaired: None,
            dedupe_summary: None,
            triage_summary: None,
        };

        apply_dedupe(&mut result);
        assert_eq!(result.dedupe_summary.as_ref().unwrap().duplicate_groups, 1);
        assert_eq!(result.recovered[1].selected_as_best, Some(true));
        assert!(result.recovered[0].duplicate_of.is_some());
    }
}
