use crate::activity::{ActivityKind, ActivityTracker};
use crate::error::{AgentError, Result};
use crate::fsm::advance_after_welcome;
use crate::llm_log::{new_llm_log_entry, publish_llm_log};
use crate::prompts::{build_system_prompt, welcome_message};
use crate::session::{AgentPhase, AgentSession};
use crate::tools::{
    after_scan_complete, execute_tool, is_set_target_tool, run_recover_blocking, run_scan_blocking,
    tool_args_preview, tool_display_name, tool_failure_hint, tool_result_hint, PhaseToolRegistry,
    ToolAction,
};
use baize_llm::{ChatMessage, LlmClient};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

use crate::events::AgentEvent;

const MAX_TOOL_ROUNDS: usize = 8;

async fn publish_session(
    session: &Arc<Mutex<AgentSession>>,
    events: &broadcast::Sender<AgentEvent>,
) {
    let snapshot = session.lock().await.for_web_transport();
    let _ = events.send(AgentEvent::SessionUpdated { session: snapshot });
}

pub struct AgentLoop {
    pub registry: PhaseToolRegistry,
    pub client: LlmClient,
}

impl AgentLoop {
    pub fn new(client: LlmClient) -> Self {
        Self {
            registry: PhaseToolRegistry::new(),
            client,
        }
    }

    pub fn init_session(&self, session: &mut AgentSession) {
        session.push_message("assistant", welcome_message());
        advance_after_welcome(session);
    }

    /// Handle a user turn. The user message must already be in `session.messages` (UI shows it
    /// immediately). The mutex is not held across LLM HTTP calls so the TUI can keep drawing.
    pub async fn handle_user_message(
        &self,
        session: Arc<Mutex<AgentSession>>,
        events: broadcast::Sender<AgentEvent>,
        activity: Arc<ActivityTracker>,
    ) -> Result<Vec<String>> {
        {
            let guard = session.lock().await;
            if guard.phase == AgentPhase::Done {
                return Err(AgentError::SessionEnded);
            }
        }

        let mut notices = Vec::new();
        let mut llm_messages = {
            let guard = session.lock().await;
            build_llm_messages(&guard)
        };

        let llm_log_store = activity.llm_log_store();

        for round in 0..MAX_TOOL_ROUNDS {
            let (tools, stop_for_ui) = {
                let guard = session.lock().await;
                let stop = guard.phase == AgentPhase::ConfirmRisk
                    || guard.pending_confirm.is_some()
                    || guard.phase == AgentPhase::Scanning
                    || guard.phase == AgentPhase::Recovering;
                (self.registry.tools_for_phase(guard.phase), stop)
            };

            if stop_for_ui {
                if {
                    let guard = session.lock().await;
                    guard.pending_confirm.is_some()
                } {
                    activity.enter_awaiting_confirm("等待确认…").await;
                }
                break;
            }

            if let Some(ChatMessage::System { content }) = llm_messages.first_mut() {
                let guard = session.lock().await;
                *content = build_system_prompt(&guard);
            }

            activity
                .set_label(ActivityKind::LlmTurn, "正在思考…")
                .await;
            publish_session(&session, &events).await;

            let request = json!({
                "model": self.client.config().model_name,
                "messages": &llm_messages,
                "tools": &tools,
            });

            let completion = match self
                .client
                .chat_with_tools(&llm_messages, &tools)
                .await
            {
                Ok(c) => {
                    let response = json!({
                        "content": c.message.content,
                        "tool_calls": c.message.tool_calls,
                        "finish_reason": c.finish_reason,
                    });
                    publish_llm_log(
                        &llm_log_store,
                        &events,
                        new_llm_log_entry(round as u8, true, request, response),
                    )
                    .await;
                    c
                }
                Err(e) => {
                    let response = json!({ "error": e.to_string() });
                    publish_llm_log(
                        &llm_log_store,
                        &events,
                        new_llm_log_entry(round as u8, false, request, response),
                    )
                    .await;
                    return Err(e.into());
                }
            };

            let assistant_content = completion.message.content.clone();
            if let Some(text) = assistant_content.as_ref().filter(|s| !s.trim().is_empty()) {
                {
                    let mut guard = session.lock().await;
                    guard.push_message("assistant", text.clone());
                }
                notices.push(text.clone());
                publish_session(&session, &events).await;
            }

            if completion.message.tool_calls.is_empty() {
                break;
            }

            llm_messages.push(ChatMessage::Assistant {
                content: assistant_content,
                tool_calls: Some(completion.message.tool_calls.clone()),
            });

            let mut start_scan = false;
            let mut start_recover = false;
            let mut start_feature_search = false;

            for tc in &completion.message.tool_calls {
                let tool_name = tc.function.name.clone();
                let args_preview = tool_args_preview(&tool_name, &tc.function.arguments);
                tracing::info!(
                    tool = %tool_name,
                    args = %args_preview,
                    "agent tool call"
                );
                {
                    let mut guard = session.lock().await;
                    let detail = if args_preview.is_empty() {
                        "调用中…".to_string()
                    } else {
                        format!("{args_preview} · 调用中…")
                    };
                    guard.push_tool_call(&tool_name, detail);
                }
                publish_session(&session, &events).await;

                let outcome_result = {
                    let mut guard = session.lock().await;
                    execute_tool(&mut guard, &tool_name, &tc.function.arguments)
                };
                let outcome = match outcome_result {
                    Ok(o) => o,
                    Err(e) => {
                        tracing::warn!(tool = %tool_name, error = %e, "agent tool failed");
                        let hint = tool_failure_hint(&tool_name, &e.to_string());
                        let err_body = serde_json::json!({
                            "ok": false,
                            "error": e.to_string(),
                            "requested_tool": tool_name,
                            "hint": hint,
                        })
                        .to_string();
                        {
                            let mut guard = session.lock().await;
                            guard.finish_tool_call(&tool_name, format!("失败: {e}"), false);
                        }
                        publish_session(&session, &events).await;
                        llm_messages.push(ChatMessage::Tool {
                            tool_call_id: tc.id.clone(),
                            content: err_body,
                        });
                        continue;
                    }
                };
                tracing::info!(
                    tool = %tool_name,
                    action = ?outcome.action,
                    "agent tool done"
                );

                {
                    let mut guard = session.lock().await;
                    let label = tool_display_name(&tool_name);
                    let hint = tool_result_hint(&tool_name, &outcome.action);
                    let detail = if args_preview.is_empty() {
                        format!("{label} — {hint}")
                    } else {
                        format!("{args_preview} — {hint}")
                    };
                    guard.finish_tool_call(&tool_name, detail, true);
                }
                publish_session(&session, &events).await;

                if is_set_target_tool(&tool_name) {
                    let probe_detail = {
                        let guard = session.lock().await;
                        guard.probe.as_ref().map(|p| {
                            format!(
                                "{} · {}",
                                p.fs_type.as_deref().unwrap_or("?"),
                                if p.ntfs { "NTFS ✓" } else { "非 NTFS" }
                            )
                        })
                    };
                    if let Some(probe_detail) = probe_detail {
                        {
                            let mut guard = session.lock().await;
                            guard.push_tool_call("probe_target", "自动探测 · 调用中…");
                            guard.finish_tool_call(
                                "probe_target",
                                format!("探测目标 — {probe_detail}"),
                                true,
                            );
                        }
                        publish_session(&session, &events).await;
                    }
                }

                llm_messages.push(ChatMessage::Tool {
                    tool_call_id: tc.id.clone(),
                    content: outcome.result_json.clone(),
                });

                match outcome.action {
                    ToolAction::None => {}
                    ToolAction::StartScan => {
                        let confirmed = {
                            let guard = session.lock().await;
                            guard.risk_confirmed
                        };
                        if confirmed {
                            start_scan = true;
                        } else {
                            tracing::warn!(
                                "ignored schedule_scan before user confirmed in UI"
                            );
                        }
                    }
                    ToolAction::StartFeatureSearch => start_feature_search = true,
                    ToolAction::StartRecover { .. } => start_recover = true,
                }

                let wait_for_confirm = {
                    let guard = session.lock().await;
                    guard.pending_confirm.is_some()
                };
                if wait_for_confirm {
                    tracing::info!("tool batch paused: waiting for user scan confirm");
                    break;
                }
            }

            if start_scan {
                notices.push("__START_SCAN__".into());
                break;
            }
            if start_feature_search {
                notices.push("__START_FEATURE_SEARCH__".into());
                break;
            }
            if start_recover {
                notices.push("__START_RECOVER__".into());
                break;
            }

            let stop_after_tools = {
                let guard = session.lock().await;
                guard.phase == AgentPhase::ConfirmRisk
                    || guard.pending_confirm.is_some()
                    || guard.phase == AgentPhase::Scanning
                    || guard.phase == AgentPhase::Recovering
            };
            if stop_after_tools {
                if {
                    let guard = session.lock().await;
                    guard.pending_confirm.is_some()
                } {
                    activity.enter_awaiting_confirm("等待确认…").await;
                }
                break;
            }

            // Another LLM round with updated phase/tools (e.g. Intent → PickTarget → ProbeTarget).
        }

        Ok(notices)
    }

    pub fn clone_client(&self) -> LlmClient {
        self.client.clone()
    }

    pub fn run_scan_sync(
        &self,
        session: &mut AgentSession,
        progress: Option<&dyn baize_io::ScanProgress>,
    ) -> Result<()> {
        crate::fsm::begin_scan(session);
        let result = run_scan_blocking(session, progress)?;
        after_scan_complete(session, result, false);
        Ok(())
    }

    pub fn run_recover_sync(&self, session: &mut AgentSession) -> Result<String> {
        crate::fsm::begin_recover(session);
        let result = run_recover_blocking(session)?;
        crate::fsm::finish_recover(session);
        Ok(format!(
            "已恢复 {} 个文件到 {}",
            result.recovered.len(),
            result.output_dir
        ))
    }
}

fn build_llm_messages(session: &AgentSession) -> Vec<ChatMessage> {
    let mut msgs = vec![ChatMessage::System {
        content: build_system_prompt(session),
    }];
    for line in &session.messages {
        match line.role.as_str() {
            "user" => msgs.push(ChatMessage::User {
                content: line.content.clone(),
            }),
            "assistant" => msgs.push(ChatMessage::Assistant {
                content: Some(line.content.clone()),
                tool_calls: None,
            }),
            "system" => msgs.push(ChatMessage::System {
                content: line.content.clone(),
            }),
            _ => {}
        }
    }
    msgs
}
