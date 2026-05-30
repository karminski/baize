#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeDetector {
    PdfEof,
    JpegEoi,
    PngIend,
    ZipEocd,
    GifTrailer,
    PeHeader,
    RtfCap,
    FixedCap,
}

#[derive(Debug, Clone, Copy)]
pub struct FileSignature {
    pub id: &'static str,
    pub extensions: &'static [&'static str],
    pub magic: &'static [u8],
    pub magic_offset: usize,
    pub max_size: u64,
    pub min_size: u64,
    pub detector: SizeDetector,
}

pub const DEFAULT_MAX_SIZE: u64 = 256 * 1024 * 1024;
pub const DEFAULT_MIN_SIZE: u64 = 512;

pub fn builtin_signatures() -> &'static [FileSignature] {
    &[
        FileSignature {
            id: "pdf",
            extensions: &["pdf"],
            magic: b"%PDF-",
            magic_offset: 0,
            max_size: DEFAULT_MAX_SIZE,
            min_size: 32,
            detector: SizeDetector::PdfEof,
        },
        FileSignature {
            id: "zip",
            extensions: &["zip", "docx", "xlsx", "pptx"],
            magic: b"PK\x03\x04",
            magic_offset: 0,
            max_size: DEFAULT_MAX_SIZE,
            min_size: 32,
            detector: SizeDetector::ZipEocd,
        },
        FileSignature {
            id: "jpeg",
            extensions: &["jpg", "jpeg"],
            magic: b"\xFF\xD8\xFF",
            magic_offset: 0,
            max_size: 32 * 1024 * 1024,
            min_size: 16,
            detector: SizeDetector::JpegEoi,
        },
        FileSignature {
            id: "png",
            extensions: &["png"],
            magic: b"\x89PNG\r\n\x1a\n",
            magic_offset: 0,
            max_size: 64 * 1024 * 1024,
            min_size: 256,
            detector: SizeDetector::PngIend,
        },
        FileSignature {
            id: "gif87",
            extensions: &["gif"],
            magic: b"GIF87a",
            magic_offset: 0,
            max_size: 32 * 1024 * 1024,
            min_size: 256,
            detector: SizeDetector::GifTrailer,
        },
        FileSignature {
            id: "gif89",
            extensions: &["gif"],
            magic: b"GIF89a",
            magic_offset: 0,
            max_size: 32 * 1024 * 1024,
            min_size: 256,
            detector: SizeDetector::GifTrailer,
        },
        FileSignature {
            id: "pe",
            extensions: &["exe", "dll"],
            magic: b"MZ",
            magic_offset: 0,
            max_size: 64 * 1024 * 1024,
            min_size: DEFAULT_MIN_SIZE,
            detector: SizeDetector::PeHeader,
        },
        FileSignature {
            id: "rtf",
            extensions: &["rtf"],
            magic: b"{\\rtf",
            magic_offset: 0,
            max_size: 16 * 1024 * 1024,
            min_size: 256,
            detector: SizeDetector::RtfCap,
        },
    ]
}

pub fn primary_extension(sig: &FileSignature) -> &'static str {
    sig.extensions[0]
}
