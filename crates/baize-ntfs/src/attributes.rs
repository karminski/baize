use crate::data_runs::ClusterRun;
use crate::{NtfsError, Result};

pub const ATTR_STANDARD_INFORMATION: u32 = 0x10;
pub const ATTR_FILE_NAME: u32 = 0x30;
pub const ATTR_DATA: u32 = 0x80;

#[derive(Debug, Clone)]
pub struct StandardInfoAttr {
    pub created: u64,
    pub modified: u64,
    pub mft_modified: u64,
    pub accessed: u64,
}

#[derive(Debug, Clone)]
pub struct FileNameAttr {
    pub parent_mft_index: u64,
    pub name: String,
    pub namespace: u8,
    pub is_directory: bool,
}

#[derive(Debug, Clone)]
pub struct AttributeValue {
    pub name: Option<String>,
    pub resident: bool,
    pub data: Vec<u8>,
    pub data_size: u64,
    pub runs: Vec<ClusterRun>,
}

#[derive(Debug, Clone)]
pub enum Attribute {
    StandardInformation(StandardInfoAttr),
    FileName(FileNameAttr),
    Data(AttributeValue),
    Other,
}

impl Attribute {
    pub fn parse(entry: u64, data: &[u8]) -> Result<Self> {
        if data.len() < 24 {
            return Err(NtfsError::AttributeParse {
                entry,
                reason: "attribute too short".into(),
            });
        }

        let attr_type = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let attr_len = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        if attr_len > data.len() {
            return Err(NtfsError::AttributeParse {
                entry,
                reason: "attribute length exceeds buffer".into(),
            });
        }

        let non_resident = data[0x08];
        let name_len = data[0x09] as usize;
        let name_offset = u16::from_le_bytes([data[0x0A], data[0x0B]]) as usize;

        let attr_name = if name_len > 0 && name_offset + name_len * 2 <= attr_len {
            Some(decode_utf16(
                &data[name_offset..name_offset + name_len * 2],
            )?)
        } else {
            None
        };

        match attr_type {
            ATTR_STANDARD_INFORMATION if non_resident == 0 => {
                let value_offset = u16::from_le_bytes([data[0x14], data[0x15]]) as usize;
                let value_len =
                    u32::from_le_bytes([data[0x10], data[0x11], data[0x12], data[0x13]]) as usize;
                if value_offset + value_len > attr_len {
                    return Err(NtfsError::AttributeParse {
                        entry,
                        reason: "$STANDARD_INFORMATION out of bounds".into(),
                    });
                }
                let value = &data[value_offset..value_offset + value_len];
                if value.len() < 0x20 {
                    return Err(NtfsError::AttributeParse {
                        entry,
                        reason: "$STANDARD_INFORMATION too short".into(),
                    });
                }
                Ok(Attribute::StandardInformation(StandardInfoAttr {
                    created: u64::from_le_bytes(value[0..8].try_into().unwrap()),
                    modified: u64::from_le_bytes(value[8..16].try_into().unwrap()),
                    mft_modified: u64::from_le_bytes(value[16..24].try_into().unwrap()),
                    accessed: u64::from_le_bytes(value[24..32].try_into().unwrap()),
                }))
            }
            ATTR_FILE_NAME if non_resident == 0 => {
                let value_offset = u16::from_le_bytes([data[0x14], data[0x15]]) as usize;
                let value_len =
                    u32::from_le_bytes([data[0x10], data[0x11], data[0x12], data[0x13]]) as usize;
                if value_offset + value_len > attr_len {
                    return Err(NtfsError::AttributeParse {
                        entry,
                        reason: "$FILE_NAME out of bounds".into(),
                    });
                }
                let value = &data[value_offset..value_offset + value_len];
                if value.len() < 0x42 {
                    return Err(NtfsError::AttributeParse {
                        entry,
                        reason: "$FILE_NAME too short".into(),
                    });
                }
                let parent_ref = u64::from_le_bytes(value[0..8].try_into().unwrap());
                let flags = u32::from_le_bytes(value[0x30..0x34].try_into().unwrap());
                let name_len_chars = value[0x40] as usize;
                let namespace = value[0x41];
                let name_start = 0x42;
                let name_end = name_start + name_len_chars * 2;
                if name_end > value.len() {
                    return Err(NtfsError::AttributeParse {
                        entry,
                        reason: "$FILE_NAME name out of bounds".into(),
                    });
                }
                let name = decode_utf16(&value[name_start..name_end])?;
                Ok(Attribute::FileName(FileNameAttr {
                    parent_mft_index: parent_ref & 0x0000_FFFF_FFFF_FFFF,
                    name,
                    namespace,
                    is_directory: flags & 0x1000_0000 != 0,
                }))
            }
            ATTR_DATA => {
                if non_resident == 0 {
                    let value_offset = u16::from_le_bytes([data[0x14], data[0x15]]) as usize;
                    let value_len =
                        u32::from_le_bytes([data[0x10], data[0x11], data[0x12], data[0x13]])
                            as usize;
                    if value_offset + value_len > attr_len {
                        return Err(NtfsError::AttributeParse {
                            entry,
                            reason: "$DATA resident out of bounds".into(),
                        });
                    }
                    let value = data[value_offset..value_offset + value_len].to_vec();
                    Ok(Attribute::Data(AttributeValue {
                        name: attr_name,
                        resident: true,
                        data_size: value.len() as u64,
                        data: value,
                        runs: Vec::new(),
                    }))
                } else {
                    let data_size = u64::from_le_bytes(data[0x30..0x38].try_into().unwrap());
                    let run_list_offset = u16::from_le_bytes([data[0x20], data[0x21]]) as usize;
                    if run_list_offset >= attr_len {
                        return Err(NtfsError::AttributeParse {
                            entry,
                            reason: "$DATA run list offset invalid".into(),
                        });
                    }
                    let runs =
                        crate::data_runs::decode_data_runs(&data[run_list_offset..attr_len])?;
                    Ok(Attribute::Data(AttributeValue {
                        name: attr_name,
                        resident: false,
                        data: Vec::new(),
                        data_size,
                        runs,
                    }))
                }
            }
            _ => Ok(Attribute::Other),
        }
    }
}

fn decode_utf16(bytes: &[u8]) -> Result<String> {
    if bytes.len() % 2 != 0 {
        return Err(NtfsError::AttributeParse {
            entry: 0,
            reason: "invalid UTF-16 length".into(),
        });
    }
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    String::from_utf16(&units).map_err(|e| NtfsError::AttributeParse {
        entry: 0,
        reason: format!("UTF-16 decode failed: {e}"),
    })
}

pub fn best_file_name(names: &[FileNameAttr]) -> Option<&FileNameAttr> {
    names.iter().max_by_key(|n| match n.namespace {
        2 => 3, // Win32
        0 => 2, // POSIX
        1 => 1, // DOS
        _ => 0,
    })
}
