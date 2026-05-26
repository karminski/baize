use crate::config::LlmConfig;
use crate::error::{LlmError, Result};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    config: LlmConfig,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    content: Option<String>,
}

impl LlmClient {
    pub fn new(config: LlmConfig) -> Result<Self> {
        config.validate_for_use()?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .map_err(|e| LlmError::Http(e.to_string()))?;
        Ok(Self { http, config })
    }

    pub fn config(&self) -> &LlmConfig {
        &self.config
    }

    pub async fn chat(&self, system: &str, user: &str) -> Result<String> {
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            match self.chat_once(system, user).await {
                Ok(text) => return Ok(text),
                Err(e) if attempt < self.config.retry_times && is_retriable(&e) => {
                    tokio::time::sleep(Duration::from_secs(self.config.retry_delay_secs)).await;
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn chat_once(&self, system: &str, user: &str) -> Result<String> {
        let url = format!("{}/chat/completions", self.config.base_url);
        let extra = self.config.build_extra_body();
        let mut body = json!({
            "model": self.config.model_name,
            "temperature": self.config.temperature,
            "top_p": self.config.top_p,
            "max_tokens": self.config.max_tokens,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user }
            ]
        });
        if !extra.as_object().map(|o| o.is_empty()).unwrap_or(true) {
            body["extra_body"] = extra;
        }
        if self.config.use_top_level_reasoning_effort() {
            if let Some(ref effort) = self.config.reasoning_effort {
                body["reasoning_effort"] = json!(effort.to_lowercase());
            }
        }

        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.config.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;
        if !status.is_success() {
            return Err(LlmError::Api(format!("HTTP {status}: {text}")));
        }
        let parsed: ChatResponse =
            serde_json::from_str(&text).map_err(|e| LlmError::Parse(e.to_string()))?;
        parsed
            .choices
            .first()
            .and_then(|c| c.message.content.clone())
            .ok_or_else(|| LlmError::Parse("empty LLM response".into()))
    }
}

fn is_retriable(err: &LlmError) -> bool {
    match err {
        LlmError::Http(_) => true,
        LlmError::Api(msg) => {
            msg.contains("408")
                || msg.contains("429")
                || msg.contains("500")
                || msg.contains("502")
                || msg.contains("503")
                || msg.contains("504")
        }
        _ => false,
    }
}

/// Blocking wrapper for CLI usage.
pub fn block_on_chat(client: &LlmClient, system: &str, user: &str) -> Result<String> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| LlmError::Http(e.to_string()))?
        .block_on(client.chat(system, user))
}

#[derive(Debug, Serialize)]
pub struct ChatRequestBody {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<serde_json::Value>,
}

pub fn is_retriable_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::REQUEST_TIMEOUT
            | StatusCode::TOO_MANY_REQUESTS
            | StatusCode::INTERNAL_SERVER_ERROR
            | StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT
    )
}
