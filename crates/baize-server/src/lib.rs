mod routes;
mod state;

use crate::state::AppState;
use axum::routing::{get, post};
use axum::Router;
use baize_llm::LlmConfig;
use std::net::SocketAddr;
use std::path::PathBuf;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Clone)]
pub struct WebOptions {
    pub port: u16,
    pub open_browser: bool,
    pub static_dir: Option<PathBuf>,
    /// Default Layer 2 carve workers for new Web sessions.
    pub default_carve_threads: usize,
    /// Default feature content probe workers for new Web sessions.
    pub default_probe_workers: Option<usize>,
}

impl Default for WebOptions {
    fn default() -> Self {
        let default_probe_workers = std::env::var("BAIZE_FEATURE_PROBE_WORKERS")
            .ok()
            .and_then(|s| s.parse().ok());
        Self {
            port: std::env::var("BAIZE_WEB_PORT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(3847),
            open_browser: true,
            static_dir: None,
            default_carve_threads: 1,
            default_probe_workers,
        }
    }
}

pub fn run_web(opts: WebOptions) -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                EnvFilter::new("baize_server=info,baize_agent=info,tower_http=info")
            }),
        )
        .init();

    LlmConfig::load_dotenv();
    let llm = LlmConfig::from_env().ok();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    rt.block_on(async move { run_web_async(opts, llm).await })
}

async fn run_web_async(
    opts: WebOptions,
    llm: Option<LlmConfig>,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = AppState::new(
        llm,
        opts.default_carve_threads,
        opts.default_probe_workers,
    );
    let api = Router::new()
        .route("/health", get(routes::health))
        .route("/volumes", get(routes::get_volumes))
        .route("/recent-images", get(routes::get_recent_images))
        .route("/recovery-history", get(routes::get_recovery_history))
        .route("/sessions", post(routes::create_session))
        .route("/sessions/{id}", get(routes::get_session))
        .route("/sessions/{id}/messages", post(routes::post_message))
        .route("/sessions/{id}/confirm", post(routes::post_confirm))
        .route("/sessions/{id}/events", get(routes::session_events))
        .route("/sessions/{id}/llm-logs", get(routes::get_llm_logs))
        .route("/sessions/{id}/scan", get(routes::get_scan))
        .route("/sessions/{id}/disk-layout", get(routes::get_disk_layout))
        .route("/sessions/{id}/scan/start", post(routes::post_scan_start))
        .route("/sessions/{id}/files/search", get(routes::search_files))
        .route("/open-folder", post(routes::open_folder))
        .with_state(state);

    let static_dir = opts
        .static_dir
        .clone()
        .or_else(resolve_static_dir)
        .filter(|p| p.exists());

    let mut app = Router::new().nest("/api", api);

    if let Some(dir) = static_dir {
        let index = dir.join("index.html");
        let serve = ServeDir::new(&dir).not_found_service(ServeFile::new(index));
        app = app.fallback_service(serve);
        tracing::info!("serving static UI from {}", dir.display());
    } else {
        tracing::warn!("web/out not found — API only; run Next.js dev server for UI");
    }

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    app = app.layer(cors).layer(
        TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
            tracing::info_span!(
                "http",
                method = %req.method(),
                uri = %req.uri(),
            )
        }),
    );

    let addr = SocketAddr::from(([127, 0, 0, 1], opts.port));
    let url = format!("http://{addr}");
    tracing::info!(
        default_carve_threads = opts.default_carve_threads,
        default_probe_workers = ?opts.default_probe_workers,
        "Baize Web listening on {url}"
    );

    if opts.open_browser {
        if webbrowser::open(&url).is_err() {
            tracing::warn!("could not open browser; visit {url} manually");
        }
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

fn resolve_static_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("BAIZE_WEB_ROOT") {
        return Some(PathBuf::from(p));
    }
    for candidate in ["web/out", "../web/out", "../../web/out"] {
        let p = PathBuf::from(candidate);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    None
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
