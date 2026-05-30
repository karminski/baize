use super::byte_match::{find_needles, path_keyword_hits, snippet_around};
use super::office_ooxml::{is_ooxml_candidate, is_ooxml_zip, probe_ooxml_bytes};
use super::pdf_probe::{is_pdf_candidate, is_pdf_header, probe_pdf_bytes};
use super::probe_limits::{file_probe_read_limit, is_file_probe_candidate};
use super::text_match::has_text_match;
use super::progress::FeatureSearchProgressReporter;
use crate::source::ensure_source_accessible;
use crate::types::{DeletedFileInfo, ScanResult};
use crate::{CoreError, Result};
use baize_io::{classify_source, SourceKind};
use baize_ntfs::{CarveOptions, CarvedVolume, NtfsVolume};
use super::types::{ContentHit, Evidence, FeatureSearchOptions, SearchProfile};
use rayon::prelude::*;
use std::path::Path;
use std::sync::Arc;

pub fn content_probe(
    target: &Path,
    scan: &ScanResult,
    candidates: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<ContentHit>> {
    ensure_source_accessible(target)?;
    let to_probe = candidates
        .iter()
        .take(opts.max_probe_files)
        .copied()
        .collect::<Vec<_>>();

    if let Some(p) = &progress {
        p.on_probe_start();
    }

    match scan.layer {
        1 => probe_layer1(target, &to_probe, profile, opts, progress),
        2 => probe_layer2(target, &to_probe, profile, opts, progress),
        3 => probe_layer3(target, &to_probe, profile, opts, progress),
        _ => Err(CoreError::Scan(format!("unknown layer {}", scan.layer))),
    }
}

fn probe_io_parallel_enabled(target: &Path, layer: u32, workers: usize) -> bool {
    workers > 1 && layer == 1 && classify_source(target) == SourceKind::File
}

fn probe_layer1(
    target: &Path,
    files: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<ContentHit>> {
    let workers = opts.normalized_probe_workers();
    if workers <= 1 {
        let mut volume = NtfsVolume::open_image(target)?;
        return probe_files_sequential(
            files,
            profile,
            opts,
            progress,
            |f, limit| {
                let data = volume.read_file_data(f.mft_index)?;
                Ok(truncate_bytes(data, limit))
            },
        );
    }
    if probe_io_parallel_enabled(target, 1, workers) {
        return probe_files_p1_l1(target, files, profile, opts, progress);
    }
    let mut volume = NtfsVolume::open_image(target)?;
    probe_files_p0(
        files,
        profile,
        opts,
        progress,
        |f, limit| {
            let data = volume.read_file_data(f.mft_index)?;
            Ok(truncate_bytes(data, limit))
        },
    )
}

fn probe_layer2(
    target: &Path,
    files: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<ContentHit>> {
    let mut volume = CarvedVolume::open_carve_with_options(target, CarveOptions::default())?;
    let read = |f: &DeletedFileInfo, limit: usize| -> Result<Vec<u8>> {
        let data = if let Some(off) = f.disk_offset {
            volume.read_data_at(off)?
        } else {
            volume.read_data_by_mft_index(f.mft_index)?
        };
        Ok(truncate_bytes(data, limit))
    };
    if opts.normalized_probe_workers() <= 1 {
        probe_files_sequential(files, profile, opts, progress, read)
    } else {
        probe_files_p0(files, profile, opts, progress, read)
    }
}

fn probe_layer3(
    target: &Path,
    files: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<ContentHit>> {
    let mut volume = crate::layer3::open_carve_volume(target, None)?;
    let read = |f: &DeletedFileInfo, limit: usize| -> Result<Vec<u8>> {
        let off = f.disk_offset.ok_or_else(|| {
            CoreError::Scan(format!("layer3 file {} missing disk_offset", f.path))
        })?;
        let size: u64 = f.size.max(1).min(limit as u64);
        let data = volume
            .read_blob(off, size)
            .map_err(|e| CoreError::Scan(e.to_string()))?;
        Ok(truncate_bytes(data, limit))
    };
    let result = if opts.normalized_probe_workers() <= 1 {
        probe_files_sequential(files, profile, opts, progress.clone(), read)
    } else {
        probe_files_p0(files, profile, opts, progress, read)
    };
    result.or_else(|_| {
        if profile.must_contain.is_empty() {
            Ok(metadata_only_hits(files, profile))
        } else {
            Ok(Vec::new())
        }
    })
}

fn metadata_only_hits(files: &[&DeletedFileInfo], profile: &SearchProfile) -> Vec<ContentHit> {
    let keywords = path_keywords(profile);
    files
        .iter()
        .filter_map(|f| {
            let ev = path_keyword_hits(&f.path, &keywords);
            if ev.is_empty() {
                return None;
            }
            Some(ContentHit {
                mft_index: f.mft_index,
                disk_offset: f.disk_offset,
                path: f.path.clone(),
                score: 0.0,
                evidence: ev,
                snippet: None,
            })
        })
        .collect()
}

fn path_keywords(profile: &SearchProfile) -> Vec<String> {
    profile
        .doc_kinds
        .iter()
        .chain(profile.should_contain.iter())
        .cloned()
        .collect()
}

fn probe_byte_limit(
    file: &DeletedFileInfo,
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
) -> usize {
    let ft = file
        .corrected_file_type
        .as_deref()
        .or(file.file_type.as_deref());
    if is_file_probe_candidate(&file.path, ft) {
        file_probe_read_limit(profile, opts, file.size)
    } else {
        opts.max_bytes_per_file
    }
}

fn probe_content_evidence(
    data: &[u8],
    path: &str,
    profile: &SearchProfile,
    max_snippet_chars: usize,
) -> (Vec<Evidence>, Option<String>) {
    let ft_ooxml = is_ooxml_candidate(path, None);
    if ft_ooxml && is_ooxml_zip(data) {
        let result = probe_ooxml_bytes(data, path, profile, max_snippet_chars);
        if !result.evidence.is_empty() {
            return (result.evidence, result.snippet);
        }
    }

    if is_pdf_candidate(path, None) && is_pdf_header(data) {
        let result = probe_pdf_bytes(data, path, profile, max_snippet_chars);
        if result.encrypted {
            return (result.evidence, None);
        }
        if !result.evidence.is_empty() {
            return (result.evidence, result.snippet);
        }
    }

    let mut evidence = find_needles(data, &profile.must_contain);
    if !profile.should_contain.is_empty() {
        evidence.extend(find_needles(data, &profile.should_contain));
    }
    let snippet = first_text_snippet(data, &evidence, max_snippet_chars);
    (evidence, snippet)
}

fn build_probe_hit(
    file: &DeletedFileInfo,
    data: Option<&[u8]>,
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    path_keywords: &[String],
) -> Option<ContentHit> {
    let mut evidence = path_keyword_hits(&file.path, path_keywords);
    let Some(data) = data else {
        if profile.must_contain.is_empty() && !evidence.is_empty() {
            return Some(ContentHit {
                mft_index: file.mft_index,
                disk_offset: file.disk_offset,
                path: file.path.clone(),
                score: 0.0,
                evidence,
                snippet: None,
            });
        }
        return None;
    };

    let (content_ev, content_snippet) =
        probe_content_evidence(data, &file.path, profile, opts.max_snippet_chars);
    evidence.extend(content_ev);

    if !profile.must_contain.is_empty() && !has_text_match(&evidence) {
        return None;
    }

    if evidence.is_empty() {
        return None;
    }

    let snippet = content_snippet.or_else(|| first_text_snippet(data, &evidence, opts.max_snippet_chars));

    Some(ContentHit {
        mft_index: file.mft_index,
        disk_offset: file.disk_offset,
        path: file.path.clone(),
        score: 0.0,
        evidence,
        snippet,
    })
}

struct ProbeSample {
    file: DeletedFileInfo,
    data: Option<Vec<u8>>,
}

fn probe_files_sequential<F>(
    files: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
    mut read: F,
) -> Result<Vec<ContentHit>>
where
    F: FnMut(&DeletedFileInfo, usize) -> Result<Vec<u8>>,
{
    let path_keywords = path_keywords(profile);
    let mut hits = Vec::new();
    for file in files {
        let limit = probe_byte_limit(file, profile, opts);
        let data = read(file, limit).ok();
        let hit = build_probe_hit(file, data.as_deref(), profile, opts, &path_keywords);
        if let Some(p) = &progress {
            p.on_probe_file(&file.path, hit.is_some());
        }
        if let Some(h) = hit {
            hits.push(h);
        }
    }
    Ok(hits)
}

fn probe_files_p0<F>(
    files: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
    mut read: F,
) -> Result<Vec<ContentHit>>
where
    F: FnMut(&DeletedFileInfo, usize) -> Result<Vec<u8>>,
{
    let path_keywords = path_keywords(profile);
    let samples: Vec<ProbeSample> = files
        .iter()
        .map(|file| {
            let limit = probe_byte_limit(file, profile, opts);
            ProbeSample {
                file: (*file).clone(),
                data: read(file, limit).ok(),
            }
        })
        .collect();

    let progress = progress.clone();
    let hits: Vec<ContentHit> = samples
        .par_iter()
        .filter_map(|sample| {
            let hit = build_probe_hit(
                &sample.file,
                sample.data.as_deref(),
                profile,
                opts,
                &path_keywords,
            );
            if let Some(p) = &progress {
                p.on_probe_file(&sample.file.path, hit.is_some());
            }
            hit
        })
        .collect();
    Ok(hits)
}

fn split_round_robin<'a>(
    files: &[&'a DeletedFileInfo],
    workers: usize,
) -> Vec<Vec<&'a DeletedFileInfo>> {
    let mut chunks: Vec<Vec<&'a DeletedFileInfo>> = vec![Vec::new(); workers];
    for (i, file) in files.iter().enumerate() {
        chunks[i % workers].push(*file);
    }
    chunks.into_iter().filter(|c| !c.is_empty()).collect()
}

fn probe_files_p1_l1(
    target: &Path,
    files: &[&DeletedFileInfo],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
    progress: Option<Arc<FeatureSearchProgressReporter>>,
) -> Result<Vec<ContentHit>> {
    let workers = opts.normalized_probe_workers();
    let path_keywords = path_keywords(profile);
    let chunks = split_round_robin(files, workers);
    let profile = profile.clone();
    let opts = opts.clone();
    let progress = progress.clone();

    let chunk_results: Result<Vec<Vec<ContentHit>>> = chunks
        .into_par_iter()
        .map(|chunk| {
            let mut volume = NtfsVolume::open_path(target).map_err(CoreError::Ntfs)?;
            let mut hits = Vec::new();
            for file in chunk {
                let limit = probe_byte_limit(file, &profile, &opts);
                let data = volume
                    .read_file_data(file.mft_index)
                    .ok()
                    .map(|d| truncate_bytes(d, limit));
                let hit =
                    build_probe_hit(file, data.as_deref(), &profile, &opts, &path_keywords);
                if let Some(p) = &progress {
                    p.on_probe_file(&file.path, hit.is_some());
                }
                if let Some(h) = hit {
                    hits.push(h);
                }
            }
            Ok(hits)
        })
        .collect();

    Ok(chunk_results?.into_iter().flatten().collect())
}

fn truncate_bytes(mut data: Vec<u8>, max: usize) -> Vec<u8> {
    data.truncate(max);
    data
}

fn first_text_snippet(data: &[u8], evidence: &[Evidence], max_chars: usize) -> Option<String> {
    evidence.iter().find_map(|e| match e {
        Evidence::ByteMatch { offset, .. } => Some(snippet_around(data, *offset as usize, max_chars)),
        Evidence::OfficeTextMatch { needle, .. } => {
            find_needles(data, &[needle.clone()])
                .into_iter()
                .find_map(|ev| match ev {
                    Evidence::ByteMatch { offset, .. } => {
                        Some(snippet_around(data, offset as usize, max_chars))
                    }
                    _ => None,
                })
        }
        Evidence::PdfTextMatch { needle, .. } => {
            find_needles(data, &[needle.clone()])
                .into_iter()
                .find_map(|ev| match ev {
                    Evidence::ByteMatch { offset, .. } => {
                        Some(snippet_around(data, offset as usize, max_chars))
                    }
                    _ => None,
                })
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_search::types::MAX_PROBE_WORKERS;

    #[test]
    fn normalized_probe_workers_clamps() {
        let mut opts = FeatureSearchOptions::default();
        assert_eq!(opts.normalized_probe_workers(), 1);
        opts.probe_workers = 0;
        assert_eq!(opts.normalized_probe_workers(), 1);
        opts.probe_workers = 999;
        assert_eq!(opts.normalized_probe_workers(), MAX_PROBE_WORKERS);
    }

    #[test]
    fn split_round_robin_distributes_evenly() {
        fn stub(mft: u64, path: &str) -> DeletedFileInfo {
            DeletedFileInfo {
                mft_index: mft,
                disk_offset: None,
                path: path.into(),
                file_name: path.into(),
                size: 100,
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
            }
        }
        let f1 = stub(1, "a");
        let f2 = stub(2, "b");
        let f3 = stub(3, "c");
        let files = vec![&f1, &f2, &f3];
        let chunks = split_round_robin(&files, 2);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 2);
        assert_eq!(chunks[1].len(), 1);
    }
}
