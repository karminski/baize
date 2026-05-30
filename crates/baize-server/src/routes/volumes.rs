use axum::Json;
use baize_io::{list_recent_images, list_volumes as io_list_volumes};

pub async fn get_volumes() -> Json<serde_json::Value> {
    match io_list_volumes() {
        Ok(v) => Json(serde_json::json!(v)),
        Err(e) => Json(serde_json::json!({ "error": e.to_string(), "volumes": [] })),
    }
}

pub async fn get_recent_images() -> Json<serde_json::Value> {
    let imgs = list_recent_images(10);
    Json(serde_json::json!(imgs))
}
