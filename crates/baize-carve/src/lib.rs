mod error;
mod quality;
mod scanner;
mod signatures;
mod size;
mod text_scan;
mod volume;

pub use error::{CarveError, Result};
pub use quality::{
    byte_entropy, printable_ratio, score_magic_blob, score_text_like_blob, QualityAssessment,
};
pub use scanner::{scan_device, scan_device_with_progress, CarvedBlob};
pub use signatures::{builtin_signatures, FileSignature};
pub use text_scan::scan_text_like_regions;
pub use volume::CarveVolume;
