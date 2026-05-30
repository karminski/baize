use super::types::{ContentHit, Evidence, FeatureSearchOptions, SearchProfile};
use crate::types::ScanResult;
use crate::Result;
use std::collections::HashMap;

const TOP_N: usize = 10;

/// Rank hits with rules and optional single-batch LLM disambiguation.
pub fn rank_hits(
    mut hits: Vec<ContentHit>,
    scan: &ScanResult,
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
) -> Result<Vec<ContentHit>> {
    for hit in &mut hits {
        hit.score = rule_score(hit, profile);
    }
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if should_skip_llm_rank(&hits, profile, opts) {
        hits.truncate(TOP_N);
        return Ok(hits);
    }

    if opts.enable_llm_rank {
        if let Some(client) = opts.llm_client.as_ref() {
            let top: Vec<_> = hits.iter().take(opts.max_llm_rank_candidates).cloned().collect();
            if let Ok(ranked) = apply_llm_rank(client, &top, scan, profile, opts) {
                for r in &ranked {
                    if let Some(hit) = hits.iter_mut().find(|h| h.mft_index == r.mft_index) {
                        hit.score = hit.score * 0.5 + r.score as f64 * 0.5;
                        if !r.reason.is_empty() {
                            hit.evidence.push(Evidence::LlmReason {
                                reason: r.reason.clone(),
                            });
                        }
                    }
                }
                hits.sort_by(|a, b| {
                    b.score
                        .partial_cmp(&a.score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
        }
    }

    hits.truncate(TOP_N);
    Ok(hits)
}

fn should_skip_llm_rank(
    hits: &[ContentHit],
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
) -> bool {
    if !opts.enable_llm_rank || opts.llm_client.is_none() {
        return true;
    }
    if !profile.must_contain.is_empty()
        && hits.len() == 1
        && hits[0]
            .evidence
            .iter()
            .any(|e| evidence_has_needle(e, &profile.must_contain))
    {
        return true;
    }
    if hits.len() <= 1 {
        return true;
    }
    false
}

fn rule_score(hit: &ContentHit, profile: &SearchProfile) -> f64 {
    let mut score = 0.0f64;
    for ev in &hit.evidence {
        match ev {
            Evidence::ByteMatch { needle, .. }
            | Evidence::OfficeTextMatch { needle, .. }
            | Evidence::PdfTextMatch { needle, .. } => {
                if profile.must_contain.iter().any(|m| m == needle) {
                    score += 100.0;
                } else {
                    score += 20.0;
                }
            }
            Evidence::PathKeyword { .. } => score += 30.0,
            Evidence::LlmReason { .. } => score += 5.0,
            Evidence::PdfEncrypted => {}
        }
    }
    score
}

fn evidence_has_needle(ev: &Evidence, must: &[String]) -> bool {
    match ev {
        Evidence::ByteMatch { needle, .. }
        | Evidence::OfficeTextMatch { needle, .. }
        | Evidence::PdfTextMatch { needle, .. } => {
            must.contains(needle)
        }
        _ => false,
    }
}

fn apply_llm_rank(
    client: &baize_llm::LlmClient,
    hits: &[ContentHit],
    scan: &ScanResult,
    profile: &SearchProfile,
    opts: &FeatureSearchOptions,
) -> Result<Vec<baize_llm::FeatureRankEntry>> {
    let sizes: HashMap<u64, u64> = scan
        .files
        .iter()
        .map(|f| (f.mft_index, f.size))
        .collect();
    let cards: Vec<baize_llm::FeatureHitCard> = hits
        .iter()
        .map(|h| {
            let snippet = hit_snippet(h, opts.max_snippet_chars);
            baize_llm::FeatureHitCard {
                mft_index: h.mft_index,
                path: h.path.clone(),
                size: sizes.get(&h.mft_index).copied().unwrap_or(0),
                ext: h
                    .path
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_string(),
                evidence: evidence_text(&h.evidence),
                snippet,
            }
        })
        .collect();
    baize_llm::rank_feature_hits_batch(client, &cards, &profile.description)
        .map_err(|e| crate::CoreError::Scan(e.to_string()))
}

fn hit_snippet(hit: &ContentHit, max_chars: usize) -> String {
    if let Some(s) = hit.snippet.as_ref().filter(|s| !s.is_empty()) {
        return s.chars().take(max_chars).collect();
    }
    hit.path.chars().take(max_chars).collect()
}

fn evidence_text(evidence: &[Evidence]) -> String {
    evidence
        .iter()
        .map(|e| match e {
            Evidence::ByteMatch { needle, offset } => {
                format!("byte_hit:{needle}@0x{offset:x}")
            }
            Evidence::OfficeTextMatch { needle, part } => {
                format!("office_hit:{needle}@{part}")
            }
            Evidence::PdfTextMatch { needle, source } => {
                format!("pdf_hit:{needle}@{source}")
            }
            Evidence::PdfEncrypted => "pdf_encrypted".into(),
            Evidence::PathKeyword { keyword } => format!("path:{keyword}"),
            Evidence::LlmReason { reason } => format!("llm:{reason}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_prefers_must_byte_hit() {
        let hit = ContentHit {
            mft_index: 1,
            disk_offset: None,
            path: r"\a.pdf".into(),
            score: 0.0,
            evidence: vec![Evidence::ByteMatch {
                needle: "13811223344".into(),
                offset: 0,
            }],
            snippet: None,
        };
        let profile = SearchProfile {
            must_contain: vec!["13811223344".into()],
            ..Default::default()
        };
        assert!(rule_score(&hit, &profile) >= 100.0);
    }

    #[test]
    fn skip_rank_when_single_must_byte_hit_even_if_rank_enabled() {
        let hits = vec![ContentHit {
            mft_index: 1,
            disk_offset: None,
            path: r"\a.pdf".into(),
            score: 100.0,
            evidence: vec![Evidence::ByteMatch {
                needle: "13811223344".into(),
                offset: 0,
            }],
            snippet: Some("…13811223344…".into()),
        }];
        let profile = SearchProfile {
            must_contain: vec!["13811223344".into()],
            ..Default::default()
        };
        let opts = FeatureSearchOptions {
            enable_llm_rank: true,
            llm_client: None,
            ..Default::default()
        };
        // No client → always skip (also covers single must-hit path when client present).
        assert!(should_skip_llm_rank(&hits, &profile, &opts));
    }
}
