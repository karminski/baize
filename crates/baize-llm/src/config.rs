use crate::error::{LlmError, Result};
use serde_json::{json, Value};
use std::env;

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub api_key: String,
    pub base_url: String,
    pub model_name: String,
    pub thinking_mode: ThinkingMode,
    pub reasoning_effort: Option<String>,
    pub reasoning_effort_mode: ReasoningEffortMode,
    pub temperature: f64,
    pub top_p: f64,
    pub max_tokens: u32,
    pub timeout_secs: u64,
    pub retry_times: u32,
    pub retry_delay_secs: u64,
    pub log_level: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkingMode {
    OpenAi,
    Kimi,
    Gemini,
    OpenRouter,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasoningEffortMode {
    Auto,
    TopLevel,
    OpenRouter,
}

impl LlmConfig {
    pub fn load_dotenv() {
        let _ = dotenvy::dotenv();
    }

    pub fn from_env() -> Result<Self> {
        Self::load_dotenv();
        let api_key = env::var("OPENAI_API_KEY").unwrap_or_default();
        let base_url =
            env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".into());
        let model_name = env::var("MODEL_NAME").unwrap_or_else(|_| "gpt-4o-mini".into());
        let thinking_mode =
            parse_thinking_mode(&env::var("THINKING_MODE").unwrap_or_else(|_| "false".into()));
        let reasoning_effort = env::var("REASONING_EFFORT").ok().filter(|s| !s.is_empty());
        let reasoning_effort_mode =
            parse_effort_mode(&env::var("REASONING_EFFORT_MODE").unwrap_or_else(|_| "auto".into()));
        Ok(Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            model_name,
            thinking_mode,
            reasoning_effort,
            reasoning_effort_mode,
            temperature: parse_f64("DEFAULT_TEMPERATURE", 1.0),
            top_p: parse_f64("DEFAULT_TOP_P", 0.95),
            max_tokens: parse_u32("DEFAULT_MAX_TOKENS", 4096),
            timeout_secs: parse_u64("DEFAULT_TIMEOUT", 900),
            retry_times: parse_u32("DEFAULT_RETRY_TIMES", 3).max(1),
            retry_delay_secs: parse_u64("DEFAULT_RETRY_DELAY", 120),
            log_level: env::var("LOG_LEVEL").unwrap_or_else(|_| "INFO".into()),
        })
    }

    pub fn validate_for_use(&self) -> Result<()> {
        if self.api_key.is_empty() {
            return Err(LlmError::Config(
                "OPENAI_API_KEY is required when --llm is enabled. Copy .env.example to .env"
                    .into(),
            ));
        }
        Ok(())
    }

    pub fn build_extra_body(&self) -> Value {
        match self.thinking_mode {
            ThinkingMode::OpenAi => json!({ "thinking": { "type": "enabled" } }),
            ThinkingMode::Kimi => json!({ "enable_thinking": true }),
            ThinkingMode::Gemini => {
                if let Some(ref effort) = self.reasoning_effort {
                    json!({ "reasoning": { "effort": effort.to_lowercase() } })
                } else {
                    json!({ "reasoning": { "enabled": true } })
                }
            }
            ThinkingMode::OpenRouter => {
                if let Some(ref effort) = self.reasoning_effort {
                    let normalized = if effort.eq_ignore_ascii_case("max") {
                        "xhigh".to_string()
                    } else {
                        effort.to_lowercase()
                    };
                    json!({ "reasoning": { "effort": normalized } })
                } else {
                    json!({ "reasoning": { "enabled": true } })
                }
            }
            ThinkingMode::Off => json!({}),
        }
    }

    pub fn use_top_level_reasoning_effort(&self) -> bool {
        match self.reasoning_effort_mode {
            ReasoningEffortMode::TopLevel => true,
            ReasoningEffortMode::OpenRouter => false,
            ReasoningEffortMode::Auto => self.base_url.contains("deepseek"),
        }
    }
}

fn parse_thinking_mode(s: &str) -> ThinkingMode {
    match s.to_lowercase().as_str() {
        "openai" => ThinkingMode::OpenAi,
        "kimi" => ThinkingMode::Kimi,
        "gemini" => ThinkingMode::Gemini,
        "openrouter" => ThinkingMode::OpenRouter,
        _ => ThinkingMode::Off,
    }
}

fn parse_effort_mode(s: &str) -> ReasoningEffortMode {
    match s.to_lowercase().as_str() {
        "top_level" => ReasoningEffortMode::TopLevel,
        "openrouter" => ReasoningEffortMode::OpenRouter,
        _ => ReasoningEffortMode::Auto,
    }
}

fn parse_f64(key: &str, default: f64) -> f64 {
    env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn parse_u32(key: &str, default: u32) -> u32 {
    env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn parse_u64(key: &str, default: u64) -> u64 {
    env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
