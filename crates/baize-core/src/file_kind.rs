//! Disk-strip file classification: exact extension + optional MIME guess.
//! Cell kind IDs must match [`crate::disk_layout`] constants.

use crate::types::DeletedFileInfo;
use std::path::Path;

pub const CELL_FILE_CODE: u8 = 11;

const CELL_FILE_IMAGE: u8 = 3;
const CELL_FILE_DOCUMENT: u8 = 4;
const CELL_FILE_VIDEO: u8 = 5;
const CELL_FILE_AUDIO: u8 = 6;
const CELL_FILE_ARCHIVE: u8 = 7;
const CELL_FILE_TEXT: u8 = 8;
const CELL_FILE_PDF: u8 = 9;
const CELL_FILE_OTHER: u8 = 10;

const CODE_EXTENSIONS: &[&str] = &[
    "c", "cc", "cpp", "cxx", "h", "hh", "hpp", "hxx", "rs", "go", "java", "py", "pyw", "js",
    "mjs", "cjs", "ts", "tsx", "jsx", "cs", "swift", "kt", "kts", "scala", "rb", "php", "lua",
    "zig", "nim", "dart", "r", "m", "mm", "inl", "inc", "cmake", "mk", "gradle", "groovy",
    "ini", "cfg", "conf", "config", "toml", "yaml", "yml", "properties", "env", "editorconfig",
    "gitignore", "dockerfile", "proto", "sql", "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd",
    "vb", "fs", "fsx", "clj", "cljs", "ex", "exs", "erl", "hrl", "hs", "lhs", "ml", "mli",
    "pl", "pm", "t", "rkt", "scm", "v", "sv", "svh", "vhd", "vhdl",
];

const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "raw", "tif", "tiff", "ico",
    "svg", "avif", "jpe",
];

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpeg", "mpg", "3gp",
];

const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "aac", "ogg", "wma", "m4a", "opus", "aiff", "aif",
];

const ARCHIVE_EXTENSIONS: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "tgz", "tbz", "zst", "lz", "lzma", "cab",
    "arj",
];

const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "log", "md", "markdown", "json", "xml", "csv", "tsv", "html", "htm", "xhtml", "css",
    "rss", "atom",
];

const DOCUMENT_EXTENSIONS: &[&str] = &[
    "doc", "docx", "xls", "xlsx", "ppt", "pptx", "rtf", "odt", "ods", "odp", "pages", "numbers",
    "key",
];

/// Last path segment extension, ASCII lower case; empty if none.
pub fn extension_from_path(file_name: &str, path: &str) -> String {
    let candidate = if file_name.contains('.') {
        file_name
    } else {
        path.rsplit(['\\', '/']).next().unwrap_or(path)
    };
    candidate
        .rsplit('.')
        .next()
        .filter(|s| !s.is_empty() && *s != candidate)
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Classify a recoverable file into a disk-strip cell kind.
pub fn classify_cell_kind(file: &DeletedFileInfo) -> u8 {
    if let Some(kind) = kind_from_type_hint(
        file.corrected_file_type
            .as_deref()
            .or(file.file_type.as_deref()),
    ) {
        return kind;
    }

    let ext = file
        .corrected_extension
        .as_deref()
        .map(str::to_ascii_lowercase)
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| extension_from_path(&file.file_name, &file.path));

    if let Some(kind) = kind_from_extension(&ext) {
        return kind;
    }

    let guess_path = if file.file_name.contains('.') {
        file.file_name.clone()
    } else if !file.path.is_empty() {
        file.path.clone()
    } else {
        return CELL_FILE_OTHER;
    };

    kind_from_mime_guess(Path::new(&guess_path))
}

fn ext_matches(ext: &str, list: &[&str]) -> bool {
    list.iter().any(|&e| ext == e)
}

fn kind_from_extension(ext: &str) -> Option<u8> {
    if ext.is_empty() {
        return None;
    }
    if ext == "pdf" {
        return Some(CELL_FILE_PDF);
    }
    if ext_matches(ext, CODE_EXTENSIONS) {
        return Some(CELL_FILE_CODE);
    }
    if ext_matches(ext, IMAGE_EXTENSIONS) {
        return Some(CELL_FILE_IMAGE);
    }
    if ext_matches(ext, VIDEO_EXTENSIONS) {
        return Some(CELL_FILE_VIDEO);
    }
    if ext_matches(ext, AUDIO_EXTENSIONS) {
        return Some(CELL_FILE_AUDIO);
    }
    if ext_matches(ext, ARCHIVE_EXTENSIONS) {
        return Some(CELL_FILE_ARCHIVE);
    }
    if ext_matches(ext, TEXT_EXTENSIONS) {
        return Some(CELL_FILE_TEXT);
    }
    if ext_matches(ext, DOCUMENT_EXTENSIONS) {
        return Some(CELL_FILE_DOCUMENT);
    }
    None
}

fn kind_from_type_hint(hint: Option<&str>) -> Option<u8> {
    let h = hint?.to_ascii_lowercase();
    if h == "pdf" || h.contains("pdf") {
        return Some(CELL_FILE_PDF);
    }
    if h.contains("image") || h == "jpeg" || h == "jpg" || h == "png" || h == "gif" {
        return Some(CELL_FILE_IMAGE);
    }
    if h.contains("video") {
        return Some(CELL_FILE_VIDEO);
    }
    if h.contains("audio") {
        return Some(CELL_FILE_AUDIO);
    }
    if h.contains("zip") || h.contains("archive") {
        return Some(CELL_FILE_ARCHIVE);
    }
    if is_code_mime_essence(&h) || h == "rust" || h == "c" || h == "cpp" {
        return Some(CELL_FILE_CODE);
    }
    if h.contains("text") || h == "json" || h == "log" || h == "csv" {
        return Some(CELL_FILE_TEXT);
    }
    if h.contains("document") || h == "docx" || h == "xlsx" || h == "pptx" {
        return Some(CELL_FILE_DOCUMENT);
    }
    kind_from_extension(&h)
}

fn kind_from_mime_guess(path: &Path) -> u8 {
    let mime = match mime_guess::from_path(path).first() {
        Some(m) => m,
        None => return CELL_FILE_OTHER,
    };
    let essence = mime.essence_str().to_ascii_lowercase();
    let type_ = mime.type_().as_str();
    let subtype = mime.subtype().as_str();

    if type_ == "image" {
        return CELL_FILE_IMAGE;
    }
    if type_ == "video" {
        return CELL_FILE_VIDEO;
    }
    if type_ == "audio" {
        return CELL_FILE_AUDIO;
    }
    if essence == "application/pdf" || subtype == "pdf" {
        return CELL_FILE_PDF;
    }
    if type_ == "application"
        && matches!(
            subtype,
            "zip" | "x-gzip" | "gzip" | "x-bzip2" | "x-rar-compressed" | "x-7z-compressed"
        )
    {
        return CELL_FILE_ARCHIVE;
    }
    if is_code_mime_essence(&essence) {
        return CELL_FILE_CODE;
    }
    if type_ == "text" {
        return CELL_FILE_TEXT;
    }
    if matches!(
        essence.as_str(),
        "application/msword"
            | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.ms-excel"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    ) {
        return CELL_FILE_DOCUMENT;
    }
    CELL_FILE_OTHER
}

fn is_code_mime_essence(essence: &str) -> bool {
    essence.starts_with("text/x-")
        || matches!(
            essence,
            "application/javascript"
                | "application/typescript"
                | "application/x-sh"
                | "application/x-python"
                | "application/x-ruby"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::DeletedFileInfo;

    fn minimal_file(name: &str, path: &str) -> DeletedFileInfo {
        DeletedFileInfo {
            mft_index: 0,
            disk_offset: Some(0),
            path: path.into(),
            file_name: name.into(),
            size: 1024,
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

    #[test]
    fn cpp_is_code_not_document() {
        let f = minimal_file("main.cpp", r"\src\main.cpp");
        assert_eq!(classify_cell_kind(&f), CELL_FILE_CODE);
    }

    #[test]
    fn ini_is_code() {
        let f = minimal_file("app.ini", r"\config\app.ini");
        assert_eq!(classify_cell_kind(&f), CELL_FILE_CODE);
    }

    #[test]
    fn pdf_by_extension() {
        let f = minimal_file("a.pdf", r"\docs\a.pdf");
        assert_eq!(classify_cell_kind(&f), CELL_FILE_PDF);
    }

    #[test]
    fn mime_guess_rust() {
        let f = minimal_file("lib.rs", r"\src\lib.rs");
        assert_eq!(classify_cell_kind(&f), CELL_FILE_CODE);
    }
}
