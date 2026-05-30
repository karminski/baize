use crate::activity::{ActivityKind, ActivityTracker};
use crate::error::{AgentError, Result};
use crate::events::{AgentEvent, LlmLogEntry};
use std::collections::VecDeque;
use crate::fsm::apply_risk_confirmed;
use crate::r#loop::AgentLoop;
use crate::session::{AgentPhase, AgentSession, IntentMode};
use crate::tools::{
    format_feature_hits_summary, run_feature_search_job, run_recover_job, run_scan_job,
    FeatureSearchJob, RecoverJob, ScanJob,
};
use baize_core::{now_ms, write_recovery_manifest, FeatureSearchProgressReporter};
use baize_io::{LogScanProgress, MultiScanProgress};
use baize_llm::LlmClient;
use baize_tui::SectorMapView;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, Mutex};

const EVENT_CAP: usize = 256;

fn recover_progress_total(session: &AgentSession) -> u64 {
    if let Some(scan) = &session.last_scan {
        let ids = session.selected_mft_ids.as_ref();
        let total: u64 = scan
            .files
            .iter()
            .filter(|f| f.recoverable)
            .filter(|f| {
                ids.map(|ids| {
                    ids.contains(&f.mft_index)
                        || f.disk_offset
                            .map(|off| ids.contains(&off))
                            .unwrap_or(false)
                })
                .unwrap_or(true)
            })
            .map(|f| f.size.max(1))
            .sum();
        if total > 0 {
            return total;
        }
    }
    session
        .probe
        .as_ref()
        .map(|p| p.total_bytes)
        .filter(|&n| n > 0)
        .unwrap_or(1)
}

fn should_auto_feature_search(session: &AgentSession) -> bool {
    session.intent_mode == Some(IntentMode::FeatureSearch)
        && session.search_profile.is_some()
        && session.last_scan.is_some()
        && matches!(
            session.phase,
            AgentPhase::Review | AgentPhase::FeatureSearch
        )
}

pub struct AgentService {
    session: Arc<Mutex<AgentSession>>,
    loop_: AgentLoop,
    events: broadcast::Sender<AgentEvent>,
    activity: Arc<ActivityTracker>,
    llm_logs: Arc<Mutex<VecDeque<LlmLogEntry>>>,
}

impl AgentService {
    pub fn new(
        output_dir: String,
        carve_threads: usize,
        probe_workers: Option<usize>,
        client: LlmClient,
    ) -> Self {
        let loop_ = AgentLoop::new(client);
        let mut session = AgentSession::new(output_dir, carve_threads, probe_workers);
        loop_.init_session(&mut session);
        let (events, _) = broadcast::channel(EVENT_CAP);
        let session = Arc::new(Mutex::new(session));
        let activity = Arc::new(ActivityTracker::new(
            Arc::clone(&session),
            events.clone(),
        ));
        Self {
            session,
            loop_,
            events,
            activity,
            llm_logs: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub async fn llm_logs_snapshot(&self) -> Vec<LlmLogEntry> {
        self.llm_logs.lock().await.iter().cloned().collect()
    }

    pub fn session_handle(&self) -> Arc<Mutex<AgentSession>> {
        Arc::clone(&self.session)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.events.subscribe()
    }

    pub fn is_busy(&self) -> bool {
        self.activity.is_busy()
    }

    fn emit(&self, event: AgentEvent) {
        let _ = self.events.send(event);
    }

    pub async fn emit_session(&self) {
        let session = self.session.lock().await.for_web_transport();
        self.emit(AgentEvent::SessionUpdated { session });
    }

    pub async fn submit_message(&self, content: String) -> Result<()> {
        if self.is_busy() {
            return Err(AgentError::Message("task in progress".into()));
        }
        {
            let mut guard = self.session.lock().await;
            if guard.phase == AgentPhase::Done {
                return Err(AgentError::SessionEnded);
            }
            if guard.phase == AgentPhase::ConfirmRisk {
                return Err(AgentError::Message(
                    "please confirm or reject the scan prompt first".into(),
                ));
            }
            guard.push_message("user", content);
        }
        self.emit_session().await;
        self.spawn_llm_turn().await
    }

    pub async fn confirm_risk(&self, accepted: bool) -> Result<AgentSession> {
        tracing::info!(accepted, "confirm_risk start");
        {
            let guard = self.session.lock().await;
            if guard.pending_confirm.is_none() {
                if self.is_busy() {
                    tracing::warn!("confirm_risk rejected: task in progress, no pending confirm");
                    return Err(AgentError::Message("task in progress".into()));
                }
                tracing::warn!("confirm_risk rejected: no confirmation pending");
                return Err(AgentError::Message("no confirmation pending".into()));
            }
        }
        self.activity
            .release(ActivityKind::AwaitingConfirm)
            .await;
        let layer_label = {
            let mut guard = self.session.lock().await;
            apply_risk_confirmed(&mut guard, accepted);
            if accepted {
                guard.layer_label().to_string()
            } else {
                String::new()
            }
        };
        tracing::info!(accepted, %layer_label, "user confirm_risk applied");
        self.emit_session().await;
        if accepted {
            {
                let mut guard = self.session.lock().await;
                guard.push_message(
                    "assistant",
                    format!("好的，正在开始{layer_label}，请稍候…"),
                );
            }
            self.emit_session().await;
            self.start_scan_after_confirm().await?;
            tracing::info!("scan scheduled after user confirm");
        }
        Ok(self.session.lock().await.clone())
    }

    /// Start a scan at the given layer (1–3). Requires probe + risk confirmation.
    pub async fn start_scan_at_layer(&self, layer: u8) -> Result<AgentSession> {
        if self.is_busy() {
            return Err(AgentError::Message("task in progress".into()));
        }
        if !(1..=3).contains(&layer) {
            return Err(AgentError::Message("layer must be 1, 2, or 3".into()));
        }

        {
            let guard = self.session.lock().await;
            if guard.phase == AgentPhase::Done {
                return Err(AgentError::SessionEnded);
            }
            if guard.target_open_path.is_none() {
                return Err(AgentError::Message("no target selected".into()));
            }
            if guard.probe.is_none() {
                return Err(AgentError::Message("target not probed yet".into()));
            }
            if !guard.risk_confirmed {
                if guard.phase == AgentPhase::ConfirmRisk && guard.pending_confirm.is_some() {
                    return Err(AgentError::Message(
                        "confirm scan risk first via /confirm".into(),
                    ));
                }
                return Err(AgentError::Message(
                    "scan risk not confirmed; complete probe and confirm first".into(),
                ));
            }
        }

        let layer_label = {
            let mut guard = self.session.lock().await;
            guard.current_layer = layer;
            guard.last_scan = None;
            guard.feature_hits = None;
            guard.phase = AgentPhase::PlanScan;
            let label = guard.layer_label().to_string();
            guard.push_message(
                "system",
                format!("用户从搜索页发起 {label}"),
            );
            label
        };

        {
            let mut guard = self.session.lock().await;
            guard.push_message(
                "assistant",
                format!("好的，正在开始{layer_label}，请稍候…"),
            );
        }
        tracing::info!(layer, %layer_label, "start_scan_at_layer");
        self.emit_session().await;
        self.start_scan_after_confirm().await?;
        Ok(self.session.lock().await.clone())
    }

    async fn start_scan_after_confirm(&self) -> Result<()> {
        tracing::info!("start_scan_after_confirm");
        self.spawn_background_scan();
        Ok(())
    }

    fn spawn_background_scan(&self) {
        let session = Arc::clone(&self.session);
        let events = self.events.clone();
        let activity = Arc::clone(&self.activity);
        let loop_client = self.loop_.clone_client();
        tokio::spawn(async move {
            AgentService::run_background_scan(session, events, activity, loop_client).await;
        });
    }

    async fn run_background_scan(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        let activity_chain = activity.clone();
        activity
            .with_activity(ActivityKind::Scan, "正在扫描…", || async {
                AgentService::run_scan_chain(session, events, activity_chain, loop_client).await;
            })
            .await;
    }

    async fn run_background_scan_after_turn(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        let activity_chain = activity.clone();
        activity
            .run_with_handoff(ActivityKind::LlmTurn, ActivityKind::Scan, "正在扫描…", || async {
                AgentService::run_scan_chain(session, events, activity_chain, loop_client).await;
            })
            .await;
    }

    async fn run_scan_chain(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        match AgentService::start_scan_inner(activity.clone(), session.clone(), events.clone())
            .await
        {
            Ok(()) => {
                let auto_feature = {
                    let guard = session.lock().await;
                    should_auto_feature_search(&guard)
                };
                if auto_feature {
                    tracing::info!("scan complete; auto-starting feature search");
                    activity
                        .run_with_handoff(
                            ActivityKind::Scan,
                            ActivityKind::FeatureSearch,
                            "特征检索中…",
                            || async {
                                match AgentService::start_feature_search_inner(
                                    session.clone(),
                                    events.clone(),
                                )
                                .await
                                {
                                    Ok(()) => {
                                        AgentService::resume_llm_turn(
                                            activity.clone(),
                                            ActivityKind::FeatureSearch,
                                            session,
                                            events,
                                            loop_client,
                                            "正在分析检索结果…",
                                        )
                                        .await;
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            error = %e,
                                            "start_feature_search_inner failed after scan"
                                        );
                                        let _ = events.send(AgentEvent::Error {
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            },
                        )
                        .await;
                } else {
                    tracing::info!("scan complete; resuming agent llm turn");
                    AgentService::resume_llm_turn(
                        activity,
                        ActivityKind::Scan,
                        session,
                        events,
                        loop_client,
                        "正在分析扫描结果…",
                    )
                    .await;
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "start_scan_inner failed");
            }
        }
    }

    fn spawn_llm_turn_detached(
        activity: Arc<ActivityTracker>,
        session: Arc<Mutex<AgentSession>>,
        loop_client: LlmClient,
        events: broadcast::Sender<AgentEvent>,
        status_line: &str,
        handoff_from: Option<ActivityKind>,
    ) {
        let status = status_line.to_string();
        tokio::spawn(async move {
            if let Some(from) = handoff_from {
                activity
                    .run_with_handoff(from, ActivityKind::LlmTurn, status, || async {
                        tracing::info!("spawn_llm_turn task started");
                        let agent = AgentLoop::new(loop_client.clone());
                        let result = agent
                            .handle_user_message(session.clone(), events.clone(), activity.clone())
                            .await;
                        tracing::info!(ok = result.is_ok(), "spawn_llm_turn handle_user_message done");
                        AgentService::finish_llm_turn(
                            activity.clone(),
                            session,
                            events,
                            loop_client,
                            result,
                        )
                        .await;
                    })
                    .await;
            } else {
                activity
                    .with_activity(ActivityKind::LlmTurn, status, || async {
                        tracing::info!("spawn_llm_turn task started");
                        let agent = AgentLoop::new(loop_client.clone());
                        let result = agent
                            .handle_user_message(session.clone(), events.clone(), activity.clone())
                            .await;
                        tracing::info!(ok = result.is_ok(), "spawn_llm_turn handle_user_message done");
                        AgentService::finish_llm_turn(
                            activity.clone(),
                            session,
                            events,
                            loop_client,
                            result,
                        )
                        .await;
                    })
                    .await;
            }
        });
    }

    async fn resume_llm_turn(
        activity: Arc<ActivityTracker>,
        from: ActivityKind,
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        loop_client: LlmClient,
        status: &str,
    ) {
        activity
            .handoff(from, ActivityKind::LlmTurn, status)
            .await;
        let agent = AgentLoop::new(loop_client.clone());
        let result = agent
            .handle_user_message(session.clone(), events.clone(), activity.clone())
            .await;
        AgentService::finish_llm_turn(
            activity.clone(),
            session,
            events,
            loop_client,
            result,
        )
        .await;
        activity.release(ActivityKind::LlmTurn).await;
    }

    async fn spawn_llm_turn(&self) -> Result<()> {
        Self::spawn_llm_turn_detached(
            Arc::clone(&self.activity),
            Arc::clone(&self.session),
            self.loop_.clone_client(),
            self.events.clone(),
            "正在处理…",
            None,
        );
        Ok(())
    }

    async fn finish_llm_turn(
        activity: Arc<ActivityTracker>,
        session: Arc<Mutex<AgentSession>>,
        service_events: broadcast::Sender<AgentEvent>,
        loop_client: LlmClient,
        result: Result<Vec<String>>,
    ) {
        match result {
            Ok(notices) => {
                let _ = events_send_session(&service_events, &session).await;
                for n in notices {
                    if n == "__START_SCAN__" {
                        AgentService::spawn_background_scan_after_turn(
                            session.clone(),
                            service_events.clone(),
                            activity.clone(),
                            loop_client.clone(),
                        );
                        return;
                    }
                    if n == "__START_FEATURE_SEARCH__" {
                        AgentService::spawn_background_feature_search_after_turn(
                            session.clone(),
                            service_events.clone(),
                            activity.clone(),
                            loop_client.clone(),
                        );
                        return;
                    }
                    if n == "__START_RECOVER__" {
                        AgentService::spawn_background_recover_after_turn(
                            session.clone(),
                            service_events.clone(),
                            activity.clone(),
                        );
                        return;
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "agent llm turn failed");
                let mut guard = session.lock().await;
                guard.push_message("system", format!("助手出错: {e}"));
                let _ = service_events.send(AgentEvent::SessionUpdated {
                    session: guard.for_web_transport(),
                });
                let _ = service_events.send(AgentEvent::Error {
                    message: e.to_string(),
                });
            }
        }

        let snapshot = session.lock().await.clone();
        if should_auto_feature_search(&snapshot) {
            tracing::info!("llm turn ended without feature search; auto-starting");
            AgentService::spawn_background_feature_search_after_turn(
                session,
                service_events,
                activity,
                loop_client,
            );
        }
    }

    fn spawn_background_scan_after_turn(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        tokio::spawn(async move {
            AgentService::run_background_scan_after_turn(
                session,
                events,
                activity,
                loop_client,
            )
            .await;
        });
    }

    fn spawn_background_feature_search_after_turn(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        tokio::spawn(async move {
            AgentService::run_background_feature_search_after_turn(
                session,
                events,
                activity,
                loop_client,
            )
            .await;
        });
    }

    fn spawn_background_recover_after_turn(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
    ) {
        tokio::spawn(async move {
            AgentService::run_background_recover_after_turn(session, events, activity).await;
        });
    }
}

async fn events_send_session(
    events: &broadcast::Sender<AgentEvent>,
    session: &Arc<Mutex<AgentSession>>,
) {
    let guard = session.lock().await;
    let _ = events.send(AgentEvent::SessionUpdated {
        session: guard.for_web_transport(),
    });
}

impl AgentService {
    pub async fn start_scan(&self) -> Result<()> {
        if self.is_busy() {
            return Err(AgentError::Message("task in progress".into()));
        }
        tracing::info!("start_scan requested");
        self.spawn_background_scan();
        Ok(())
    }

    async fn emit_task_error(
        activity: &Arc<ActivityTracker>,
        session: &Arc<Mutex<AgentSession>>,
        events: &broadcast::Sender<AgentEvent>,
        message: String,
        phase: AgentPhase,
    ) {
        {
            let mut guard = session.lock().await;
            guard.push_message("system", message.clone());
            guard.phase = phase;
        }
        activity.clear_all().await;
        let _ = events.send(AgentEvent::Error { message });
    }

    async fn start_scan_inner(
        activity: Arc<ActivityTracker>,
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
    ) -> Result<()> {
        let (job, label, total_bytes) = {
            let mut guard = session.lock().await;
            crate::fsm::begin_scan(&mut guard);
            let job = ScanJob::from_session(&guard)?;
            let label = guard.layer_label().to_string();
            let total = guard
                .probe
                .as_ref()
                .map(|p| p.total_bytes)
                .filter(|&n| n > 0)
                .unwrap_or(1);
            (job, label, total)
        };
        activity
            .set_label(ActivityKind::Scan, format!("正在{label}…"))
            .await;
        tracing::info!(path = %job.path, layer = ?job.layer, "scan job starting");
        let _ = events.send(AgentEvent::SessionUpdated {
            session: session.lock().await.for_web_transport(),
        });

        let map = Arc::new(SectorMapView::for_embedded(label.clone(), total_bytes));
        let _ = events.send(AgentEvent::ScanProgress {
            snapshot: map.snapshot(),
        });

        let map_poll = Arc::clone(&map);
        let events_poll = events.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_poll = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop_poll.load(Ordering::Relaxed) {
                let _ = events_poll.send(AgentEvent::ScanProgress {
                    snapshot: map_poll.snapshot(),
                });
                std::thread::sleep(Duration::from_millis(400));
            }
        });

        let result = tokio::task::spawn_blocking({
            let map = Arc::clone(&map);
            let log_label = label.clone();
            move || {
                let logger = LogScanProgress::new(log_label);
                let progress = MultiScanProgress::new(vec![
                    map.as_ref() as &dyn baize_io::ScanProgress,
                    &logger as &dyn baize_io::ScanProgress,
                ]);
                run_scan_job(&job, Some(&progress))
            }
        })
        .await
        .map_err(|e| AgentError::Message(e.to_string()));

        let result = match result {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                Self::emit_task_error(
                    &activity,
                    &session,
                    &events,
                    format!("扫描失败: {e}"),
                    AgentPhase::PlanScan,
                )
                .await;
                return Err(e);
            }
            Err(e) => {
                stop.store(true, Ordering::Relaxed);
                let err = AgentError::Message(e.to_string());
                Self::emit_task_error(
                    &activity,
                    &session,
                    &events,
                    format!("扫描失败: {err}"),
                    AgentPhase::PlanScan,
                )
                .await;
                return Err(err);
            }
        };

        stop.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(110));

        let _ = events.send(AgentEvent::ScanProgress {
            snapshot: map.snapshot(),
        });

        let (recoverable_count, layer, web_session) = {
            let mut guard = session.lock().await;
            let layer = guard.current_layer;
            let recoverable_count = result.recoverable_count;
            let deleted_count = result.deleted_count;
            crate::tools::after_scan_complete(&mut guard, result, true);
            let auto_feature = should_auto_feature_search(&guard);
            let layer_label = guard.layer_label().to_string();
            guard.push_message(
                "system",
                if auto_feature {
                    format!(
                        "扫描完成（{layer_label}）。共 {deleted_count} 个已删除项，其中 {recoverable_count} 个可恢复。\
                         已保存特征检索条件，将自动进行特征匹配检索（勿等待用户再次发言）。"
                    )
                } else {
                    format!(
                        "扫描完成。共 {deleted_count} 个已删除项，其中 {recoverable_count} 个可恢复。\
                         请立即根据用户意图继续（勿等待用户再次发言）：\
                         调用 get_scan_digest 了解概况；若 intent_mode 为 feature_search 则 search_by_features。"
                    )
                },
            );
            let web_session = guard.for_web_transport();
            (recoverable_count, layer, web_session)
        };

        tracing::info!(
            recoverable_count,
            layer,
            disk_layout = web_session.last_scan.as_ref().map(|s| s.disk_layout.is_some()),
            scan_layers = web_session.scan_layers.len(),
            "emitting scan_complete"
        );
        let _ = events.send(AgentEvent::ScanComplete {
            recoverable_count,
            layer,
            session: web_session,
        });
        let _ = events.send(AgentEvent::SessionUpdated {
            session: session.lock().await.for_web_transport(),
        });

        let needs_layout = {
            let guard = session.lock().await;
            guard.disk_layout_pending
        };
        if needs_layout {
            let session_job = Arc::clone(&session);
            let events_job = events.clone();
            tokio::spawn(async move {
                crate::disk_layout_job::run_disk_layout_job(session_job, events_job).await;
            });
        }

        Ok(())
    }

    async fn start_recover_inner(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
    ) -> Result<()> {
        let (job, total_bytes) = {
            let mut guard = session.lock().await;
            crate::fsm::begin_recover(&mut guard);
            let job = RecoverJob::from_session(&guard)?;
            let total_bytes = recover_progress_total(&guard);
            (job, total_bytes)
        };
        let _ = events.send({
            let guard = session.lock().await;
            AgentEvent::SessionUpdated {
                session: guard.for_web_transport(),
            }
        });

        let label = "正在恢复文件".to_string();
        let map = Arc::new(SectorMapView::for_embedded(label.clone(), total_bytes));
        let _ = events.send(AgentEvent::RecoverProgress {
            snapshot: map.snapshot(),
        });

        let map_poll = Arc::clone(&map);
        let events_poll = events.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_poll = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop_poll.load(Ordering::Relaxed) {
                let _ = events_poll.send(AgentEvent::RecoverProgress {
                    snapshot: map_poll.snapshot(),
                });
                std::thread::sleep(Duration::from_millis(400));
            }
        });

        let result = tokio::task::spawn_blocking({
            let map = Arc::clone(&map);
            let log_label = label.clone();
            move || {
                let logger = LogScanProgress::new(log_label);
                let progress = MultiScanProgress::new(vec![
                    map.as_ref() as &dyn baize_io::ScanProgress,
                    &logger as &dyn baize_io::ScanProgress,
                ]);
                run_recover_job(&job, Some(&progress))
            }
        })
        .await
        .map_err(|e| AgentError::Message(e.to_string()));

        let result = match result {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(110));
                return Err(e);
            }
            Err(e) => {
                stop.store(true, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(110));
                return Err(AgentError::Message(e.to_string()));
            }
        };

        stop.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(110));

        let _ = events.send(AgentEvent::RecoverProgress {
            snapshot: map.snapshot(),
        });

        if let Err(e) = write_recovery_manifest(&result, now_ms()) {
            tracing::warn!(error = %e, "failed to write recovery manifest");
        }

        let (recovered_count, output_dir) = {
            let mut guard = session.lock().await;
            crate::fsm::finish_recover(&mut guard);
            guard.push_message(
                "assistant",
                format!(
                    "已恢复 {} 个文件到 {}",
                    result.recovered.len(),
                    result.output_dir
                ),
            );
            (result.recovered.len(), result.output_dir.clone())
        };

        tracing::info!(recovered_count, %output_dir, "recover complete");
        let _ = events.send(AgentEvent::RecoverComplete {
            recovered_count,
            output_dir,
        });
        let _ = events.send({
            let guard = session.lock().await;
            AgentEvent::SessionUpdated {
                session: guard.for_web_transport(),
            }
        });
        Ok(())
    }

    async fn run_background_recover_after_turn(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
    ) {
        let result = activity
            .run_with_handoff(
                ActivityKind::LlmTurn,
                ActivityKind::Recover,
                "正在恢复文件…",
                || async { AgentService::start_recover_inner(session.clone(), events.clone()).await },
            )
            .await;
        match result {
            Ok(()) => tracing::info!("recover job finished"),
            Err(e) => {
                tracing::warn!(error = %e, "start_recover_inner failed");
                Self::emit_task_error(
                    &activity,
                    &session,
                    &events,
                    format!("恢复失败: {e}"),
                    AgentPhase::Decide,
                )
                .await;
            }
        }
    }

    pub async fn start_feature_search(&self) -> Result<()> {
        if self.is_busy() {
            return Err(AgentError::Message("task in progress".into()));
        }
        let session = Arc::clone(&self.session);
        let events = self.events.clone();
        let activity = Arc::clone(&self.activity);
        let loop_client = self.loop_.clone_client();
        tokio::spawn(async move {
            AgentService::run_background_feature_search(session, events, activity, loop_client)
                .await;
        });
        Ok(())
    }

    async fn run_background_feature_search(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        activity
            .with_activity(ActivityKind::FeatureSearch, "特征检索中…", || async {
                match AgentService::start_feature_search_inner(session.clone(), events.clone())
                    .await
                {
                    Ok(()) => {
                        AgentService::resume_llm_turn(
                            activity.clone(),
                            ActivityKind::FeatureSearch,
                            session,
                            events,
                            loop_client,
                            "正在分析检索结果…",
                        )
                        .await;
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "start_feature_search_inner failed");
                        let _ = events.send(AgentEvent::Error {
                            message: e.to_string(),
                        });
                    }
                }
            })
            .await;
    }

    async fn run_background_feature_search_after_turn(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
        loop_client: LlmClient,
    ) {
        activity
            .run_with_handoff(
                ActivityKind::LlmTurn,
                ActivityKind::FeatureSearch,
                "特征检索中…",
                || async {
                    match AgentService::start_feature_search_inner(session.clone(), events.clone())
                        .await
                    {
                        Ok(()) => {
                            AgentService::resume_llm_turn(
                                activity.clone(),
                                ActivityKind::FeatureSearch,
                                session,
                                events,
                                loop_client,
                                "正在分析检索结果…",
                            )
                            .await;
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "start_feature_search_inner failed");
                            let _ = events.send(AgentEvent::Error {
                                message: e.to_string(),
                            });
                        }
                    }
                },
            )
            .await;
    }

    async fn start_feature_search_inner(
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
    ) -> Result<()> {
        let job = {
            let mut guard = session.lock().await;
            crate::fsm::advance_to_feature_search(&mut guard);
            guard.push_message("assistant", "正在按特征检索候选文件，请稍候…");
            FeatureSearchJob::from_session(&guard)?
        };
        let read_limit = job.opts.max_bytes_per_file;
        let _ = events.send({
            let guard = session.lock().await;
            AgentEvent::SessionUpdated {
                session: guard.for_web_transport(),
            }
        });

        let events_progress = events.clone();
        let progress = FeatureSearchProgressReporter::with_update_hook(
            read_limit,
            Some(Arc::new(move |snap| {
                tracing::info!(
                    phase = %snap.phase_label,
                    probed = snap.files_probed,
                    total = snap.files_to_probe,
                    matches = snap.match_count,
                    path = ?snap.current_path,
                    "feature search progress"
                );
                let _ = events_progress.send(AgentEvent::FeatureSearchProgress {
                    snapshot: snap,
                });
            })),
        );

        let progress_job = progress.clone();
        let hits = tokio::task::spawn_blocking(move || {
            run_feature_search_job(&job, Some(progress_job))
        })
        .await
        .map_err(|e| AgentError::Message(e.to_string()));

        let hits = match hits {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => return Err(e),
            Err(e) => return Err(AgentError::Message(e.to_string())),
        };

        let hit_count = hits.len();
        let (summary, system_note) = {
            let guard = session.lock().await;
            let layer = guard.current_layer;
            let summary = format_feature_hits_summary(
                &hits,
                guard.search_profile.as_ref(),
                layer,
            );
            let system_note = if hits.is_empty() && layer < 3 {
                format!(
                    "特征检索完成，0 个匹配（{}）。请向用户说明 Layer 1 的局限，并建议 schedule_deeper_scan 进入 {}。",
                    guard.layer_label(),
                    match layer {
                        1 => "Layer 2 或 Layer 3",
                        _ => "Layer 3",
                    }
                )
            } else {
                format!(
                    "特征检索完成，{hit_count} 个匹配（{}）。请根据结果继续：展示候选、recover_selected，或补充线索后重试。",
                    guard.layer_label()
                )
            };
            (summary, system_note)
        };
        {
            let mut guard = session.lock().await;
            crate::tools::after_feature_search_complete(&mut guard, hits);
            guard.push_message("assistant", summary);
            guard.push_message("system", system_note);
        }

        let _ = events.send(AgentEvent::FeatureSearchComplete { hit_count });
        let _ = events.send({
            let guard = session.lock().await;
            AgentEvent::SessionUpdated {
                session: guard.for_web_transport(),
            }
        });
        Ok(())
    }
}
