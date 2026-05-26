#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityAssessment {
    pub score: u8,
    pub reason: String,
}

impl QualityAssessment {
    pub fn new(score: u8, reason: impl Into<String>) -> Self {
        Self {
            score: score.min(100),
            reason: reason.into(),
        }
    }
}

pub fn score_magic_blob(data: &[u8], file_type: &str, integrity: &str) -> QualityAssessment {
    let mut score = match integrity {
        "carved" => 75,
        "truncated" => 45,
        _ => 55,
    };
    let mut reasons = vec![format!("integrity={integrity}")];

    match file_type {
        "pdf" => score_pdf(data, &mut score, &mut reasons),
        "jpeg" => score_jpeg(data, &mut score, &mut reasons),
        "png" => score_png(data, &mut score, &mut reasons),
        "gif87" | "gif89" => score_gif(data, &mut score, &mut reasons),
        "zip" => score_zip(data, &mut score, &mut reasons),
        "pe" => score_pe(data, &mut score, &mut reasons),
        "rtf" => score_rtf(data, &mut score, &mut reasons),
        "text" | "log" | "csv" | "json" => score_text(data, &mut score, &mut reasons),
        _ => reasons.push("unknown type".into()),
    }

    if data.len() < 32 {
        score = score.saturating_sub(30);
        reasons.push("very small blob".into());
    }

    QualityAssessment::new(score, reasons.join("; "))
}

pub fn score_text_like_blob(data: &[u8], file_type: &str) -> QualityAssessment {
    let printable = printable_ratio(data);
    let entropy = byte_entropy(data);
    let mut score: u8 = if printable >= 95 {
        80
    } else if printable >= 85 {
        65
    } else {
        35
    };
    let mut reasons = vec![
        format!("printable_ratio={printable}"),
        format!("entropy={entropy:.2}"),
    ];

    if entropy > 7.5 {
        score = score.saturating_sub(25);
        reasons.push("high entropy".into());
    }
    if matches!(file_type, "log" | "csv" | "json") {
        score += 5;
        reasons.push(format!("classified as {file_type}"));
    }
    QualityAssessment::new(score, reasons.join("; "))
}

pub fn printable_ratio(data: &[u8]) -> u8 {
    if data.is_empty() {
        return 0;
    }
    let printable = data
        .iter()
        .filter(|&&b| b == b'\n' || b == b'\r' || b == b'\t' || (32..=126).contains(&b))
        .count();
    ((printable * 100) / data.len()).min(100) as u8
}

pub fn byte_entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let len = data.len() as f64;
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / len;
            -p * p.log2()
        })
        .sum()
}

fn score_pdf(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(b"%PDF-") {
        *score += 10;
        reasons.push("valid pdf header".into());
    }
    if data.windows(5).any(|w| w == b"%%EOF") {
        *score += 15;
        reasons.push("pdf eof found".into());
    }
    let object_count = data.windows(5).filter(|w| *w == b" obj").count();
    if object_count > 0 {
        *score += 5;
        reasons.push(format!("pdf objects={object_count}"));
    }
}

fn score_jpeg(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        *score += 10;
        reasons.push("jpeg soi found".into());
    }
    if data.ends_with(&[0xFF, 0xD9]) || data.windows(2).any(|w| w == [0xFF, 0xD9]) {
        *score += 15;
        reasons.push("jpeg eoi found".into());
    }
}

fn score_png(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        *score += 10;
        reasons.push("png header found".into());
    }
    if memchr::memmem::find(data, b"IEND").is_some() {
        *score += 15;
        reasons.push("png iend found".into());
    }
}

fn score_gif(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        *score += 10;
        reasons.push("gif header found".into());
    }
    if data.contains(&0x3B) {
        *score += 10;
        reasons.push("gif trailer found".into());
    }
}

fn score_zip(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(b"PK\x03\x04") {
        *score += 10;
        reasons.push("zip local header found".into());
    }
    if data.windows(4).any(|w| w == b"PK\x05\x06") {
        *score += 20;
        reasons.push("zip eocd found".into());
    }
    let text = String::from_utf8_lossy(data);
    if text.contains("word/") || text.contains("xl/") || text.contains("ppt/") {
        *score += 5;
        reasons.push("office payload path found".into());
    }
}

fn score_pe(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(b"MZ") {
        *score += 10;
        reasons.push("mz header found".into());
    }
    if data.windows(4).any(|w| w == b"PE\0\0") {
        *score += 15;
        reasons.push("pe signature found".into());
    }
}

fn score_rtf(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    if data.starts_with(br"{\rtf") {
        *score += 15;
        reasons.push("rtf header found".into());
    }
    if data.contains(&b'}') {
        *score += 5;
        reasons.push("rtf closing brace found".into());
    }
}

fn score_text(data: &[u8], score: &mut u8, reasons: &mut Vec<String>) {
    let text_score = score_text_like_blob(data, "text");
    *score = (*score).max(text_score.score);
    reasons.push(text_score.reason);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_complete_pdf_higher_than_fake_pdf() {
        let real = b"%PDF-1.4\n1 0 obj<<>>endobj\n%%EOF\n";
        let fake = b"%PDF-random bytes without footer";

        assert!(score_magic_blob(real, "pdf", "carved").score >= 90);
        assert!(score_magic_blob(fake, "pdf", "truncated").score < 80);
    }

    #[test]
    fn text_like_score_penalizes_high_entropy_data() {
        let text = b"2026-05-26 INFO hello world\n2026-05-26 INFO done\n";
        let noise: Vec<u8> = (0..255).collect();

        assert!(
            score_text_like_blob(text, "log").score > score_text_like_blob(&noise, "text").score
        );
    }
}
