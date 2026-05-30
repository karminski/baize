use baize_llm::{
    repair_pdf_trailer, repair_rtf_fragment, repair_sqlite_pages, repair_zip_central_directory,
};

#[test]
fn repairs_pdf_with_heuristic_trailer() {
    let repaired = repair_pdf_trailer(b"%PDF-1.4\n1 0 obj<<>>endobj\n").unwrap();
    assert_eq!(repaired.extension, "pdf");
    assert!(repaired.data.windows(5).any(|w| w == b"%%EOF"));
    assert_eq!(repaired.repair_kind, "pdf_trailer_heuristic");
}

#[test]
fn repairs_rtf_brace_balance() {
    let repaired = repair_rtf_fragment(br"{\rtf1\ansi hello").unwrap();
    assert!(String::from_utf8(repaired.data).unwrap().ends_with('}'));
}

#[test]
fn sqlite_repair_trims_to_page_boundary() {
    let mut data = vec![0u8; 1600];
    data[..16].copy_from_slice(b"SQLite format 3\0");
    data[16..18].copy_from_slice(&512u16.to_be_bytes());
    let repaired = repair_sqlite_pages(&data).unwrap();
    assert_eq!(repaired.data.len(), 1536);
    assert_eq!(repaired.repair_kind, "sqlite_page_align");
}

#[test]
fn zip_repair_rebuilds_central_directory() {
    let name = b"note.txt";
    let payload = b"hello";
    let mut data = vec![0x50, 0x4B, 0x03, 0x04, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    data.extend_from_slice(&[0, 0, 0, 0]);
    data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    data.extend_from_slice(&(name.len() as u16).to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(name);
    data.extend_from_slice(payload);

    let repaired = repair_zip_central_directory(&data).unwrap().unwrap();
    assert!(repaired.data.windows(4).any(|w| w == b"PK\x05\x06"));
}
