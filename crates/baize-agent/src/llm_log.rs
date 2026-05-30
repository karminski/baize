use crate::events::LlmLogEntry;
use baize_core::now_ms;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

pub const MAX_LLM_LOG_ENTRIES: usize = 80;
const MAX_JSON_BYTES: usize = 256 * 1024;

static LLM_LOG_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn next_llm_log_id() -> String {
    let n = LLM_LOG_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("llm-{n}")
}

pub fn truncate_json_value(mut value: Value) -> Value {
    let serialized = value.to_string();
    if serialized.len() <= MAX_JSON_BYTES {
        return value;
    }
    if let Value::Object(ref mut map) = value {
        map.insert("truncated".into(), Value::Bool(true));
        map.insert(
            "_preview".into(),
            Value::String(serialized.chars().take(4096).collect()),
        );
        map.insert(
            "_original_bytes".into(),
            Value::Number(serialized.len().into()),
        );
    } else {
        return serde_json::json!({
            "truncated": true,
            "_preview": serialized.chars().take(4096).collect::<String>(),
            "_original_bytes": serialized.len(),
        });
    }
    value
}

pub fn new_llm_log_entry(
    round: u8,
    ok: bool,
    request: Value,
    response: Value,
) -> LlmLogEntry {
    LlmLogEntry {
        id: next_llm_log_id(),
        at_ms: now_ms(),
        round,
        ok,
        request,
        response: truncate_json_value(response),
    }
}

pub async fn publish_llm_log(
    store: &Arc<Mutex<VecDeque<LlmLogEntry>>>,
    events: &broadcast::Sender<crate::events::AgentEvent>,
    entry: LlmLogEntry,
) {
    let mut guard = store.lock().await;
    guard.push_back(entry.clone());
    while guard.len() > MAX_LLM_LOG_ENTRIES {
        guard.pop_front();
    }
    drop(guard);
    let _ = events.send(crate::events::AgentEvent::LlmLog { entry });
}
