use crate::attributes::{Attribute, AttributeValue, FileNameAttr, StandardInfoAttr};

pub const MFT_MAGIC: u32 = 0x454C_4946; // "FILE"

pub const FLAG_IN_USE: u16 = 0x0001;
pub const FLAG_DIRECTORY: u16 = 0x0002;

#[derive(Debug, Clone)]
pub struct MftEntry {
    pub index: u64,
    pub is_deleted: bool,
    pub is_directory: bool,
    pub file_names: Vec<FileNameAttr>,
    pub standard_info: Option<StandardInfoAttr>,
    pub data_attribute: Option<AttributeValue>,
}

pub fn parse_mft_entry(index: u64, record: &[u8]) -> crate::Result<MftEntry> {
    use crate::NtfsError;

    if record.len() < 0x20 {
        return Err(NtfsError::InvalidMftMagic { entry: index });
    }

    let magic = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
    if magic != MFT_MAGIC {
        return Err(NtfsError::InvalidMftMagic { entry: index });
    }

    let attr_offset = u16::from_le_bytes([record[0x14], record[0x15]]) as usize;
    let flags = u16::from_le_bytes([record[0x16], record[0x17]]);
    let used_size =
        u32::from_le_bytes([record[0x18], record[0x19], record[0x1A], record[0x1B]]) as usize;

    let mut file_names = Vec::new();
    let mut standard_info = None;
    let mut data_attribute = None;

    let end = used_size.min(record.len());
    let mut offset = attr_offset;
    while offset + 4 <= end {
        let attr_type = u32::from_le_bytes([
            record[offset],
            record[offset + 1],
            record[offset + 2],
            record[offset + 3],
        ]);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = u32::from_le_bytes([
            record[offset + 4],
            record[offset + 5],
            record[offset + 6],
            record[offset + 7],
        ]) as usize;
        if attr_len < 24 || offset + attr_len > record.len() {
            break;
        }

        let attr = Attribute::parse(index, &record[offset..offset + attr_len])?;
        match attr {
            Attribute::StandardInformation(info) => standard_info = Some(info),
            Attribute::FileName(name) => file_names.push(name),
            Attribute::Data(data) if data.name.is_none() => {
                if data_attribute.is_none() {
                    data_attribute = Some(data);
                }
            }
            Attribute::Data(_) | Attribute::Other => {}
        }

        offset += attr_len;
    }

    Ok(MftEntry {
        index,
        is_deleted: flags & FLAG_IN_USE == 0,
        is_directory: flags & FLAG_DIRECTORY != 0,
        file_names,
        standard_info,
        data_attribute,
    })
}
