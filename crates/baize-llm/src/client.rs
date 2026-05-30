use crate::config::LlmConfig;
use crate::error::{LlmError, Result};
use reqwest::RequestBuilder;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{json, Value};
use std::env;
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
        let http = build_http_client(&config)?;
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

    pub async fn post_chat_json(&self, body: Value) -> Result<String> {
        let url = chat_completions_url(&self.config.base_url);
        let key_len = self.config.api_key.trim().len();
        let resp = apply_auth_headers(
            self.http.post(&url),
            &self.config.base_url,
            &self.config.api_key,
        )?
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
            return Err(LlmError::Api(format!(
                "HTTP {status} POST {url} (auth_key_len={key_len}): {text}"
            )));
        }
        Ok(text)
    }

    async fn chat_once(&self, system: &str, user: &str) -> Result<String> {
        let url = chat_completions_url(&self.config.base_url);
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
        self.config.merge_chat_body_extras(&mut body);
        if self.config.use_top_level_reasoning_effort() {
            if let Some(ref effort) = self.config.reasoning_effort {
                body["reasoning_effort"] = json!(effort.to_lowercase());
            }
        }

        let key_len = self.config.api_key.trim().len();
        let resp = apply_auth_headers(
            self.http.post(&url),
            &self.config.base_url,
            &self.config.api_key,
        )?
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
            return Err(LlmError::Api(format!(
                "HTTP {status} POST {url} (auth_key_len={key_len}): {text}"
            )));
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

pub(crate) fn is_retriable(err: &LlmError) -> bool {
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

/// Blocking wrapper for CLI usage. Safe inside an existing Tokio runtime (Web agent).
pub fn block_on_chat(client: &LlmClient, system: &str, user: &str) -> Result<String> {
    block_on_async(client.chat(system, user))
}

pub(crate) fn block_on_async<F>(future: F) -> F::Output
where
    F: std::future::Future,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        tokio::task::block_in_place(|| handle.block_on(future))
    } else {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime")
            .block_on(future)
    }
}

fn build_http_client(config: &LlmConfig) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(config.timeout_secs));
    // System HTTP proxies on Windows often strip Authorization headers.
    if env::var("BAIZE_USE_SYSTEM_PROXY").ok().as_deref() != Some("1") {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| LlmError::Http(e.to_string()))
}

fn chat_completions_url(base_url: &str) -> String {
    format!("{}/chat/completions", base_url.trim_end_matches('/'))
}

fn apply_auth_headers(
    builder: RequestBuilder,
    base_url: &str,
    api_key: &str,
) -> Result<RequestBuilder> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(LlmError::Config(
            "OPENAI_API_KEY is empty when building HTTP request".into(),
        ));
    }
    let mut req = builder.header("Authorization", format!("Bearer {key}"));
    if base_url.contains("dashscope") {
        req = req.header("X-DashScope-API-Key", key);
    }
    Ok(req)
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
