use crate::state::AppState;
use async_stream::stream;
use baize_agent::{AgentEvent, DEFAULT_FILE_LIST_LIMIT, filter_candidates_with_limit};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        Json,
    },
};
use serde::Deserialize;
use std::convert::Infallible;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct CreateSessionBody {
    pub output_dir: Option<String>,
    #[serde(default)]
    pub carve_threads: Option<usize>,
    #[serde(default)]
    pub probe_workers: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct MessageBody {
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct ConfirmBody {
    pub accepted: bool,
}

#[derive(Debug, Deserialize)]
pub struct StartScanBody {
    pub layer: u8,
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub async fn create_session(
    State(state): State<AppState>,
    Json(body): Json<CreateSessionBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (id, service) = state
        .create_session(body.output_dir, body.carve_threads, body.probe_workers)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let session = service.session_handle().lock().await.for_web_transport();
    Ok(Json(serde_json::json!({
        "session_id": id,
        "session": session,
    })))
}

pub async fn get_session(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let service = state.get_service(id).await.ok_or(StatusCode::NOT_FOUND)?;
    let session = service.session_handle().lock().await.for_web_transport();
    Ok(Json(serde_json::json!({ "session": session })))
}

pub async fn post_message(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<MessageBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    let preview: String = body.content.chars().take(80).collect();
    tracing::info!(%id, len = body.content.len(), preview = %preview, "POST /sessions/:id/messages");
    let service = state
        .get_service(id)
        .await
        .ok_or((StatusCode::NOT_FOUND, "session not found".into()))?;
    service
        .submit_message(body.content)
        .await
        .map_err(|e| {
            tracing::warn!(%id, error = %e, "submit_message failed");
            (StatusCode::BAD_REQUEST, e.to_string())
        })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn post_confirm(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<ConfirmBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    tracing::info!(%id, accepted = body.accepted, "POST /sessions/:id/confirm");
    let service = state
        .get_service(id)
        .await
        .ok_or((StatusCode::NOT_FOUND, "session not found".into()))?;
    let session = service
        .confirm_risk(body.accepted)
        .await
        .map_err(|e| {
            tracing::warn!(%id, error = %e, "confirm_risk failed");
            (StatusCode::BAD_REQUEST, e.to_string())
        })?;
    tracing::info!(%id, accepted = body.accepted, phase = ?session.phase, "confirm_risk ok");
    Ok(Json(serde_json::json!({ "session": session.for_web_transport() })))
}

pub async fn post_scan_start(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<StartScanBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    tracing::info!(%id, layer = body.layer, "POST /sessions/:id/scan/start");
    let service = state
        .get_service(id)
        .await
        .ok_or((StatusCode::NOT_FOUND, "session not found".into()))?;
    let session = service
        .start_scan_at_layer(body.layer)
        .await
        .map_err(|e| {
            tracing::warn!(%id, error = %e, "start_scan_at_layer failed");
            (StatusCode::BAD_REQUEST, e.to_string())
        })?;
    tracing::info!(%id, layer = body.layer, phase = ?session.phase, "scan/start ok");
    Ok(Json(serde_json::json!({ "session": session.for_web_transport() })))
}

pub async fn get_llm_logs(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let service = state.get_service(id).await.ok_or(StatusCode::NOT_FOUND)?;
    let entries = service.llm_logs_snapshot().await;
    Ok(Json(serde_json::json!({ "entries": entries })))
}

pub async fn get_scan(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let service = state.get_service(id).await.ok_or(StatusCode::NOT_FOUND)?;
    let handle = service.session_handle();
    let guard = handle.lock().await;
    let scan = guard.last_scan.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(serde_json::json!({ "scan": scan })))
}

pub async fn get_disk_layout(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let service = state.get_service(id).await.ok_or(StatusCode::NOT_FOUND)?;
    let handle = service.session_handle();
    let guard = handle.lock().await;
    let scan = guard.last_scan.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let layout = scan
        .disk_layout
        .as_ref()
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(serde_json::json!({
        "disk_layout": layout,
        "pending": guard.disk_layout_pending,
        "progress": guard.disk_layout_progress,
    })))
}

pub async fn search_files(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let service = state.get_service(id).await.ok_or(StatusCode::NOT_FOUND)?;
    let handle = service.session_handle();
    let guard = handle.lock().await;
    let scan = guard.last_scan.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let hits = filter_candidates_with_limit(
        scan,
        &q.q,
        q.limit.unwrap_or(DEFAULT_FILE_LIST_LIMIT),
    );
    Ok(Json(serde_json::json!({ "files": hits })))
}

pub async fn session_events(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    let service = state.get_service(id).await.ok_or(StatusCode::NOT_FOUND)?;
    let mut rx = service.subscribe();

    let stream = stream! {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(json) = serde_json::to_string(&ev) {
                        yield Ok(Event::default().event(event_name(&ev)).data(json));
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    };

    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

fn event_name(ev: &AgentEvent) -> &'static str {
    match ev {
        AgentEvent::SessionUpdated { .. } => "session_updated",
        AgentEvent::ScanProgress { .. } => "scan_progress",
        AgentEvent::ScanComplete { .. } => "scan_complete",
        AgentEvent::DiskLayoutProgress { .. } => "disk_layout_progress",
        AgentEvent::DiskLayoutComplete { .. } => "disk_layout_complete",
        AgentEvent::RecoverProgress { .. } => "recover_progress",
        AgentEvent::RecoverComplete { .. } => "recover_complete",
        AgentEvent::FeatureSearchProgress { .. } => "feature_search_progress",
        AgentEvent::FeatureSearchComplete { .. } => "feature_search_complete",
        AgentEvent::Error { .. } => "error",
        AgentEvent::LlmLog { .. } => "llm_log",
    }
}
