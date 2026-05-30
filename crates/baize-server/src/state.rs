use baize_agent::AgentService;
use baize_llm::{LlmClient, LlmConfig};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

pub struct SessionEntry {
    pub service: Arc<AgentService>,
}

#[derive(Clone)]
pub struct AppState {
    pub llm: Option<LlmConfig>,
    default_carve_threads: usize,
    default_probe_workers: Option<usize>,
    sessions: Arc<RwLock<HashMap<Uuid, SessionEntry>>>,
}

impl AppState {
    pub fn new(
        llm: Option<LlmConfig>,
        default_carve_threads: usize,
        default_probe_workers: Option<usize>,
    ) -> Self {
        Self {
            llm,
            default_carve_threads,
            default_probe_workers,
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn create_session(
        &self,
        output_dir: Option<String>,
        carve_threads: Option<usize>,
        probe_workers: Option<usize>,
    ) -> Result<(Uuid, Arc<AgentService>), String> {
        let output = resolve_output_dir(output_dir)?;
        let client = match &self.llm {
            Some(cfg) => LlmClient::new(cfg.clone()).map_err(|e| e.to_string())?,
            None => {
                return Err(
                    "LLM not configured — copy .env.example to .env and set OPENAI_API_KEY"
                        .into(),
                );
            }
        };

        let carve_threads = carve_threads.unwrap_or(self.default_carve_threads);
        let probe_workers = probe_workers.or(self.default_probe_workers);
        let service = Arc::new(AgentService::new(output, carve_threads, probe_workers, client));
        let id = Uuid::new_v4();
        self.sessions
            .write()
            .await
            .insert(id, SessionEntry {
                service: Arc::clone(&service),
            });
        service.emit_session().await;
        Ok((id, service))
    }

    pub async fn get_service(&self, id: Uuid) -> Option<Arc<AgentService>> {
        self.sessions
            .read()
            .await
            .get(&id)
            .map(|e| Arc::clone(&e.service))
    }
}

fn resolve_output_dir(raw: Option<String>) -> Result<String, String> {
    let base = raw.unwrap_or_else(default_output_base);
    let path = PathBuf::from(&base);
    let path = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let session_dir = path.join(format!("session-{ts}"));
    std::fs::create_dir_all(&session_dir).map_err(|e| e.to_string())?;
    if path.to_string_lossy().contains("..") {
        return Err("invalid output path".into());
    }
    Ok(session_dir.to_string_lossy().into_owned())
}

fn default_output_base() -> String {
    baize_io::default_recover_output_base()
}
