use crate::attributes::best_file_name;
use crate::carve::CarvedRecord;
use serde::{Deserialize, Serialize};

pub const ROOT_MFT_INDEX: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathConfidence {
    High,
    Partial,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputLayout {
    Tree,
    Flat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathResult {
    pub path: String,
    pub file_name: String,
    pub confidence: PathConfidence,
    pub output_layout: OutputLayout,
    pub flat_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TreeStats {
    pub high: usize,
    pub partial: usize,
    pub flat: usize,
}

/// Build name index from carved records: mft_index -> (parent, name).
pub fn build_name_index(records: &[CarvedRecord]) -> Vec<Option<(u64, String)>> {
    let max_index = records.iter().map(|r| r.mft_index).max().unwrap_or(0) as usize;
    let mut index = vec![None; max_index + 1];

    for record in records {
        if let Some(name) = best_file_name(&record.entry.file_names) {
            let slot = record.mft_index as usize;
            if slot >= index.len() {
                index.resize(slot + 1, None);
            }
            index[slot] = Some((name.parent_mft_index, name.name.clone()));
        }
    }

    index
}

pub fn resolve_path(record: &CarvedRecord, name_index: &[Option<(u64, String)>]) -> PathResult {
    let Some(name_attr) = best_file_name(&record.entry.file_names) else {
        return PathResult {
            path: format!("mft_{}.bin", record.mft_index),
            file_name: format!("mft_{}.bin", record.mft_index),
            confidence: PathConfidence::Flat,
            output_layout: OutputLayout::Flat,
            flat_reason: Some("missing_file_name".into()),
        };
    };

    let file_name = name_attr.name.clone();
    let (path, confidence, flat_reason) =
        build_path_for_index(record.mft_index, name_index, &file_name);

    let output_layout = match confidence {
        PathConfidence::Flat => OutputLayout::Flat,
        _ => OutputLayout::Tree,
    };

    PathResult {
        path,
        file_name,
        confidence,
        output_layout,
        flat_reason,
    }
}

fn build_path_for_index(
    index: u64,
    name_index: &[Option<(u64, String)>],
    file_name: &str,
) -> (String, PathConfidence, Option<String>) {
    let Some((parent, name)) = name_index.get(index as usize).and_then(|v| v.clone()) else {
        return (
            file_name.to_string(),
            PathConfidence::Flat,
            Some("name_index_missing".into()),
        );
    };

    let mut parts = vec![name];
    let mut current = parent;
    let mut guard = 0usize;
    let mut chain_broken = false;
    let mut break_reason = None;

    while current != ROOT_MFT_INDEX && guard < 64 {
        guard += 1;
        if current == index {
            chain_broken = true;
            break_reason = Some("parent_cycle".into());
            break;
        }
        let Some((parent, name)) = name_index.get(current as usize).and_then(|v| v.clone()) else {
            chain_broken = true;
            break_reason = Some("parent_chain_broken".into());
            break;
        };
        parts.push(name);
        current = parent;
    }

    if current != ROOT_MFT_INDEX && !chain_broken {
        chain_broken = true;
        break_reason = Some("parent_chain_broken".into());
    }

    parts.reverse();

    if chain_broken {
        let partial_path = format!("\\?\\{}", parts.join("\\"));
        return (partial_path, PathConfidence::Partial, break_reason);
    }

    (
        format!("\\{}", parts.join("\\")),
        PathConfidence::High,
        None,
    )
}

pub fn compute_tree_stats(paths: &[PathResult]) -> TreeStats {
    let mut stats = TreeStats::default();
    for p in paths {
        match p.confidence {
            PathConfidence::High => stats.high += 1,
            PathConfidence::Partial => stats.partial += 1,
            PathConfidence::Flat => stats.flat += 1,
        }
    }
    stats
}

pub fn build_layer2_warnings(stats: &TreeStats) -> Vec<String> {
    let mut warnings = vec!["Layer 2: quick-format NTFS carve mode.".into()];
    if stats.flat > 0 {
        warnings.push(format!(
            "Directory tree reconstruction failed for {} file(s); flat layout will be used on recover.",
            stats.flat
        ));
    }
    if stats.partial > 0 {
        warnings.push(format!(
            "Partial path recovery for {} file(s) (broken parent chain).",
            stats.partial
        ));
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attributes::{AttributeValue, FileNameAttr};
    use crate::mft::MftEntry;

    fn carved(idx: u64, parent: u64, name: &str) -> CarvedRecord {
        CarvedRecord {
            disk_offset: idx * 1024,
            record_size: 1024,
            mft_index: idx,
            sequence: 1,
            entry: MftEntry {
                index: idx,
                is_deleted: true,
                is_directory: false,
                file_names: vec![FileNameAttr {
                    parent_mft_index: parent,
                    name: name.into(),
                    namespace: 2,
                    is_directory: false,
                }],
                standard_info: None,
                data_attribute: Some(AttributeValue {
                    name: None,
                    resident: true,
                    data: vec![0],
                    data_size: 1,
                    runs: vec![],
                }),
            },
            raw: vec![0; 1024],
        }
    }

    #[test]
    fn high_confidence_full_chain() {
        let records = vec![
            carved(5, 5, "."),
            carved(20, 5, "docs"),
            carved(42, 20, "report.txt"),
        ];
        let index = build_name_index(&records);
        let path = resolve_path(&records[2], &index);
        assert_eq!(path.confidence, PathConfidence::High);
        assert!(path.path.contains("docs"));
        assert!(path.path.contains("report.txt"));
    }

    #[test]
    fn flat_when_no_file_name() {
        let records = vec![CarvedRecord {
            disk_offset: 0,
            record_size: 1024,
            mft_index: 99,
            sequence: 1,
            entry: MftEntry {
                index: 99,
                is_deleted: true,
                is_directory: false,
                file_names: vec![],
                standard_info: None,
                data_attribute: Some(AttributeValue {
                    name: None,
                    resident: true,
                    data: vec![0],
                    data_size: 1,
                    runs: vec![],
                }),
            },
            raw: vec![0; 1024],
        }];
        let index = build_name_index(&records);
        let path = resolve_path(&records[0], &index);
        assert_eq!(path.confidence, PathConfidence::Flat);
    }
}
