use crate::{NtfsError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterRun {
    pub lcn: u64,
    pub cluster_count: u64,
}

/// Decode NTFS data run list into absolute cluster runs.
pub fn decode_data_runs(run_list: &[u8]) -> Result<Vec<ClusterRun>> {
    let mut runs = Vec::new();
    let mut offset = 0usize;
    let mut current_lcn: i64 = 0;

    while offset < run_list.len() {
        let header = run_list[offset];
        if header == 0 {
            break;
        }
        offset += 1;

        let length_bytes = (header & 0x0F) as usize;
        let offset_bytes = ((header >> 4) & 0x0F) as usize;
        if length_bytes == 0 {
            return Err(NtfsError::DataRun("zero-length run".into()));
        }
        if offset + length_bytes + offset_bytes > run_list.len() {
            return Err(NtfsError::DataRun("truncated run list".into()));
        }

        let length =
            read_run_number(&run_list[offset..offset + length_bytes], length_bytes)? as u64;
        offset += length_bytes;

        if offset_bytes > 0 {
            let lcn_delta =
                read_run_number(&run_list[offset..offset + offset_bytes], offset_bytes)?;
            current_lcn = current_lcn.saturating_add(lcn_delta);
            offset += offset_bytes;
        }

        if length == 0 {
            continue;
        }

        if current_lcn < 0 {
            return Err(NtfsError::DataRun(format!("negative LCN {current_lcn}")));
        }

        runs.push(ClusterRun {
            lcn: current_lcn as u64,
            cluster_count: length,
        });
    }

    Ok(runs)
}

fn read_run_number(bytes: &[u8], size: usize) -> Result<i64> {
    let mut value: i64 = 0;
    for (i, &b) in bytes.iter().enumerate() {
        value |= (b as i64) << (8 * i);
    }
    let shift = size * 8;
    if shift < 64 {
        let sign_bit = 1i64 << (shift - 1);
        if value & sign_bit != 0 {
            value |= !((1i64 << shift) - 1);
        }
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_single_run() {
        // header: 1 length byte, 1 offset byte
        // length=4 (0x04), offset=10 (0x0A)
        let data = [0x11, 0x04, 0x0A, 0x00];
        let runs = decode_data_runs(&data).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].lcn, 10);
        assert_eq!(runs[0].cluster_count, 4);
    }
}
