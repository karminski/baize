use axum::Json;
use baize_core::{list_recovery_history, DEFAULT_MAX_SESSIONS};

pub async fn get_recovery_history() -> Json<serde_json::Value> {
    let sessions = list_recovery_history(DEFAULT_MAX_SESSIONS);
    Json(serde_json::json!({ "sessions": sessions }))
}
