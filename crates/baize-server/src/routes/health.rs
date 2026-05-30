use axum::Json;
use baize_llm::LlmConfig;
use serde_json::json;

pub async fn health() -> Json<serde_json::Value> {
    let llm_ok = LlmConfig::from_env()
        .and_then(|c| c.validate_for_use().map(|_| ()))
        .is_ok();
    Json(json!({
        "ok": true,
        "llm_configured": llm_ok,
    }))
}
