use std::path::PathBuf;

fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Default base directory for recovered files (`~/baize-recovered` or `./baize-recovered`).
pub fn default_recover_output_base() -> String {
    user_home()
        .map(|h| h.join("baize-recovered").to_string_lossy().into_owned())
        .unwrap_or_else(|| "./baize-recovered".into())
}

/// Resolved base path for recovery history listing (honors `BAIZE_RECOVER_BASE` for tests).
pub fn recover_output_base_path() -> PathBuf {
    if let Ok(p) = std::env::var("BAIZE_RECOVER_BASE") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    PathBuf::from(default_recover_output_base())
}
