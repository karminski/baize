use super::types::Evidence;

pub fn has_text_match(evidence: &[Evidence]) -> bool {
    evidence.iter().any(|e| {
        matches!(
            e,
            Evidence::ByteMatch { .. }
                | Evidence::OfficeTextMatch { .. }
                | Evidence::PdfTextMatch { .. }
        )
    })
}
