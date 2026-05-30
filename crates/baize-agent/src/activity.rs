use crate::events::{AgentEvent, LlmLogEntry};
use crate::session::AgentSession;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityKind {
    LlmTurn,
    Scan,
    FeatureSearch,
    Recover,
    AwaitingConfirm,
}

impl ActivityKind {
    fn is_blocking(self) -> bool {
        !matches!(self, ActivityKind::AwaitingConfirm)
    }

    fn priority(self) -> u8 {
        match self {
            ActivityKind::Recover => 5,
            ActivityKind::Scan => 4,
            ActivityKind::FeatureSearch => 3,
            ActivityKind::LlmTurn => 2,
            ActivityKind::AwaitingConfirm => 1,
        }
    }
}

struct ActivityState {
    active: HashSet<ActivityKind>,
    labels: HashMap<ActivityKind, String>,
}

impl ActivityState {
    fn new() -> Self {
        Self {
            active: HashSet::new(),
            labels: HashMap::new(),
        }
    }

    fn is_blocking(&self) -> bool {
        self.active.iter().any(|k| k.is_blocking())
    }

    fn status_line(&self) -> Option<String> {
        self.active
            .iter()
            .max_by_key(|k| k.priority())
            .and_then(|k| self.labels.get(k).cloned())
    }
}

pub struct ActivityTracker {
    state: Mutex<ActivityState>,
    blocking: AtomicBool,
    session: Arc<Mutex<AgentSession>>,
    events: broadcast::Sender<AgentEvent>,
    llm_logs: Arc<Mutex<VecDeque<LlmLogEntry>>>,
}

impl ActivityTracker {
    pub fn new(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
    ) -> Self {
        Self {
            state: Mutex::new(ActivityState::new()),
            blocking: AtomicBool::new(false),
            session,
            events,
            llm_logs: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn llm_log_store(&self) -> Arc<Mutex<VecDeque<LlmLogEntry>>> {
        Arc::clone(&self.llm_logs)
    }

    pub async fn llm_logs_snapshot(&self) -> Vec<LlmLogEntry> {
        self.llm_logs.lock().await.iter().cloned().collect()
    }

    pub fn is_busy(&self) -> bool {
        self.blocking.load(Ordering::Relaxed)
    }

    pub async fn acquire(&self, kind: ActivityKind, label: impl Into<String>) {
        let label = label.into();
        {
            let mut state = self.state.lock().await;
            state.active.insert(kind);
            state.labels.insert(kind, label);
        }
        self.sync_session().await;
    }

    pub async fn release(&self, kind: ActivityKind) {
        {
            let mut state = self.state.lock().await;
            state.active.remove(&kind);
            state.labels.remove(&kind);
        }
        self.sync_session().await;
    }

    pub async fn handoff(&self, from: ActivityKind, to: ActivityKind, label: &str) {
        {
            let mut state = self.state.lock().await;
            state.active.remove(&from);
            state.labels.remove(&from);
            state.active.insert(to);
            state.labels.insert(to, label.to_string());
        }
        self.sync_session().await;
    }

    pub async fn set_label(&self, kind: ActivityKind, label: impl Into<String>) {
        let label = label.into();
        {
            let mut state = self.state.lock().await;
            if state.active.contains(&kind) {
                state.labels.insert(kind, label);
            }
        }
        self.sync_session().await;
    }

    pub async fn enter_awaiting_confirm(&self, label: &str) {
        {
            let mut state = self.state.lock().await;
            state.active.remove(&ActivityKind::LlmTurn);
            state.labels.remove(&ActivityKind::LlmTurn);
            state.active.insert(ActivityKind::AwaitingConfirm);
            state.labels.insert(ActivityKind::AwaitingConfirm, label.to_string());
        }
        self.sync_session().await;
        tracing::info!("agent waiting for user scan confirm; activity released for confirm API");
    }

    pub async fn clear_all(&self) {
        {
            let mut state = self.state.lock().await;
            state.active.clear();
            state.labels.clear();
        }
        self.sync_session().await;
    }

    pub async fn with_activity<F, Fut, T>(
        self: &Arc<Self>,
        kind: ActivityKind,
        label: impl Into<String>,
        fut: F,
    ) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        self.acquire(kind, label).await;
        let result = fut().await;
        self.release(kind).await;
        result
    }

    pub async fn run_with_handoff<F, Fut, T>(
        self: &Arc<Self>,
        from: ActivityKind,
        to: ActivityKind,
        label: impl Into<String>,
        fut: F,
    ) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        let label = label.into();
        self.handoff(from, to, &label).await;
        let result = fut().await;
        self.release(to).await;
        result
    }

    async fn sync_session(&self) {
        let (blocking, status_line) = {
            let state = self.state.lock().await;
            (state.is_blocking(), state.status_line())
        };
        self.blocking.store(blocking, Ordering::Relaxed);
        {
            let mut guard = self.session.lock().await;
            guard.set_activity(blocking, status_line);
        }
        let session = self.session.lock().await.for_web_transport();
        let _ = self.events.send(AgentEvent::SessionUpdated { session });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::AgentSession;
    use tokio::sync::broadcast;

    fn test_tracker() -> (Arc<ActivityTracker>, Arc<Mutex<AgentSession>>) {
        let session = Arc::new(Mutex::new(AgentSession::new("/tmp/out".into(), 1, None)));
        let (events, _) = broadcast::channel(8);
        let tracker = Arc::new(ActivityTracker::new(Arc::clone(&session), events));
        (tracker, session)
    }

    #[tokio::test]
    async fn acquire_and_release_updates_busy() {
        let (tracker, session) = test_tracker();
        assert!(!tracker.is_busy());

        tracker.acquire(ActivityKind::LlmTurn, "正在处理…").await;
        assert!(tracker.is_busy());
        assert!(session.lock().await.busy);
        assert_eq!(
            session.lock().await.status_line.as_deref(),
            Some("正在处理…")
        );

        tracker.release(ActivityKind::LlmTurn).await;
        assert!(!tracker.is_busy());
        assert!(!session.lock().await.busy);
        assert!(session.lock().await.status_line.is_none());
    }

    #[tokio::test]
    async fn with_activity_releases_on_scope_end() {
        let (tracker, session) = test_tracker();
        tracker
            .with_activity(ActivityKind::Recover, "正在恢复文件…", || async {
                assert!(tracker.is_busy());
            })
            .await;
        assert!(!tracker.is_busy());
        assert!(!session.lock().await.busy);
    }

    #[tokio::test]
    async fn handoff_keeps_busy_true() {
        let (tracker, session) = test_tracker();
        tracker.acquire(ActivityKind::LlmTurn, "正在处理…").await;
        tracker
            .handoff(ActivityKind::LlmTurn, ActivityKind::Recover, "正在恢复文件…")
            .await;
        assert!(tracker.is_busy());
        assert_eq!(
            session.lock().await.status_line.as_deref(),
            Some("正在恢复文件…")
        );
        tracker.release(ActivityKind::Recover).await;
        assert!(!tracker.is_busy());
    }

    #[tokio::test]
    async fn awaiting_confirm_is_not_blocking() {
        let (tracker, session) = test_tracker();
        tracker.acquire(ActivityKind::LlmTurn, "正在处理…").await;
        tracker.enter_awaiting_confirm("等待确认…").await;
        assert!(!tracker.is_busy());
        assert!(!session.lock().await.busy);
        assert_eq!(
            session.lock().await.status_line.as_deref(),
            Some("等待确认…")
        );
    }

    #[tokio::test]
    async fn release_is_idempotent() {
        let (tracker, _) = test_tracker();
        tracker.acquire(ActivityKind::Scan, "正在扫描…").await;
        tracker.release(ActivityKind::Scan).await;
        tracker.release(ActivityKind::Scan).await;
        assert!(!tracker.is_busy());
    }

    #[tokio::test]
    async fn status_line_uses_highest_priority_activity() {
        let (tracker, session) = test_tracker();
        tracker.acquire(ActivityKind::LlmTurn, "正在处理…").await;
        tracker.acquire(ActivityKind::Scan, "正在扫描…").await;
        assert_eq!(
            session.lock().await.status_line.as_deref(),
            Some("正在扫描…")
        );
        tracker.release(ActivityKind::Scan).await;
        assert_eq!(
            session.lock().await.status_line.as_deref(),
            Some("正在处理…")
        );
    }
}
