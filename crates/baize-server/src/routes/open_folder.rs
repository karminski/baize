use axum::{
    http::StatusCode,
    response::Json,
};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
pub struct OpenFolderBody {
    pub path: String,
}

pub async fn open_folder(
    Json(body): Json<OpenFolderBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let path = validate_folder_path(&body.path)?;
    open_in_file_manager(&path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

fn validate_folder_path(raw: &str) -> Result<PathBuf, (StatusCode, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err((StatusCode::BAD_REQUEST, "invalid path".into()));
    }

    let path = Path::new(trimmed);
    if !path.exists() {
        return Err((StatusCode::NOT_FOUND, "path does not exist".into()));
    }

    let canonical = path
        .canonicalize()
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    if !canonical.is_dir() {
        return Err((StatusCode::BAD_REQUEST, "not a directory".into()));
    }

    Ok(canonical)
}

fn open_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_path() {
        assert!(validate_folder_path("").is_err());
    }

    #[test]
    fn rejects_missing_path() {
        assert!(validate_folder_path(r"C:\nonexistent-baize-path-xyz").is_err());
    }
}
