use crate::error::{LlmError, Result};
use serde_json::{json, Value};
use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// How `.env` was located and whether loading succeeded.
#[derive(Debug, Clone)]
pub struct EnvLoadReport {
    pub cwd: PathBuf,
    pub method: String,
    pub loaded_from: Option<PathBuf>,
    pub load_error: Option<String>,
    pub dotenv_candidates: Vec<PathBuf>,
}

impl LlmConfig {
    /// Load `.env` from the current directory, parent directories, or `BAIZE_ENV_FILE`.
    ///
    /// Uses override semantics so values from `.env` win over empty placeholders already
    /// present in the process environment (a common cause of "missing API key" at runtime).
    pub fn load_dotenv() {
        let _ = Self::load_dotenv_with_report();
    }

    pub fn load_dotenv_with_report() -> EnvLoadReport {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let dotenv_candidates = list_dotenv_candidates(&cwd);

        if let Ok(path) = env::var("BAIZE_ENV_FILE") {
            let path = path.trim();
            if !path.is_empty() {
                let path_buf = PathBuf::from(path);
                let load_error = dotenvy::from_path_override(&path_buf).err().map(|e| e.to_string());
                return EnvLoadReport {
                    cwd,
                    method: "BAIZE_ENV_FILE".into(),
                    loaded_from: Some(path_buf),
                    load_error,
                    dotenv_candidates,
                };
            }
        }

        if let Some(path) = find_dotenv_upwards_from(&cwd) {
            let load_error = dotenvy::from_path_override(&path).err().map(|e| e.to_string());
            return EnvLoadReport {
                cwd,
                method: "search_parents".into(),
                loaded_from: Some(path),
                load_error,
                dotenv_candidates,
            };
        }

        let load_error = dotenvy::dotenv_override().err().map(|e| e.to_string());
        EnvLoadReport {
            cwd,
            method: "dotenv_override(cwd)".into(),
            loaded_from: dotenv_candidates.first().cloned(),
            load_error,
            dotenv_candidates,
        }
    }

    pub fn from_env() -> Result<Self> {
        let (config, _) = Self::from_env_with_report()?;
        Ok(config)
    }

    pub fn from_env_with_report() -> Result<(Self, EnvLoadReport)> {
        let report = Self::load_dotenv_with_report();
        Ok((Self::from_process_env()?, report))
    }

    /// Print LLM-related env diagnostics to stderr (safe for TUI: use before entering alt screen).
    pub fn print_startup_diagnostics(report: &EnvLoadReport, config: &Self) {
        let mut out = std::io::stderr().lock();
        let _ = writeln!(out, "[baize] === LLM environment ===");
        let _ = writeln!(out, "[baize] cwd: {}", report.cwd.display());
        let _ = writeln!(out, "[baize] load method: {}", report.method);
        match &report.loaded_from {
            Some(p) => {
                let _ = writeln!(out, "[baize] .env file: {}", p.display());
                let _ = writeln!(
                    out,
                    "[baize] .env exists on disk: {}",
                    p.is_file()
                );
            }
            None => {
                let _ = writeln!(out, "[baize] .env file: (none selected)");
            }
        }
        if let Some(err) = &report.load_error {
            let _ = writeln!(out, "[baize] .env load error: {err}");
        }
        if !report.dotenv_candidates.is_empty() {
            let _ = write!(out, "[baize] .env candidates:");
            for p in &report.dotenv_candidates {
                let _ = write!(out, " {}", p.display());
            }
            let _ = writeln!(out);
        }
        let _ = writeln!(
            out,
            "[baize] OPENAI_API_KEY: {}",
            mask_secret(&config.api_key)
        );
        let _ = writeln!(out, "[baize] OPENAI_BASE_URL: {}", config.base_url);
        let _ = writeln!(out, "[baize] MODEL_NAME: {}", config.model_name);
        let _ = writeln!(
            out,
            "[baize] THINKING_MODE: {:?}",
            config.thinking_mode
        );
        if config.base_url.contains("dashscope") && config.thinking_mode == ThinkingMode::OpenAi {
            let _ = writeln!(
                out,
                "[baize] hint: DashScope works best with THINKING_MODE=false or kimi (not openai)"
            );
        }
        let _ = writeln!(out, "[baize] http proxy: {}", proxy_mode_label());
        let _ = writeln!(out, "[baize] ===========================");
        let _ = out.flush();
    }

    fn from_process_env() -> Result<Self> {
        let api_key = normalize_env_value(env::var("OPENAI_API_KEY").unwrap_or_default());
        let base_url = normalize_env_value(
            env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".into()),
        );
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
            let hint = find_dotenv_upwards()
                .map(|p| format!(" (looked for .env near {})", p.display()))
                .unwrap_or_else(|| {
                    " (no .env found from current directory; run from the repo root or set BAIZE_ENV_FILE)".into()
                });
            return Err(LlmError::Config(format!(
                "OPENAI_API_KEY is required. Copy .env.example to .env and set your key{hint}"
            )));
        }
        Ok(())
    }

    /// Short summary for startup diagnostics (never includes the API key).
    pub fn redacted_summary(&self) -> String {
        format!(
            "LLM endpoint: {} | model: {} | api_key: {}",
            self.base_url,
            self.model_name,
            if self.api_key.is_empty() {
                "missing"
            } else {
                "set"
            }
        )
    }

    pub fn build_extra_body(&self) -> Value {
        // DashScope compatible API expects enable_thinking, not OpenAI-style thinking.type.
        if self.base_url.contains("dashscope") {
            return match self.thinking_mode {
                ThinkingMode::OpenAi | ThinkingMode::Kimi => {
                    json!({ "enable_thinking": true })
                }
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
            };
        }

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

    /// Merge provider-specific fields into a chat.completions JSON body.
    pub fn merge_chat_body_extras(&self, body: &mut Value) {
        let extra = self.build_extra_body();
        if extra
            .as_object()
            .map(|o: &serde_json::Map<String, Value>| o.is_empty())
            .unwrap_or(true)
        {
            return;
        }
        if self.base_url.contains("dashscope") {
            if let (Some(body_obj), Some(extra_obj)) = (body.as_object_mut(), extra.as_object()) {
                for (k, v) in extra_obj {
                    body_obj.insert(k.clone(), v.clone());
                }
            }
        } else {
            body["extra_body"] = extra;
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

fn normalize_env_value(raw: String) -> String {
    let trimmed = raw.trim().trim_end_matches('\r');
    if (trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with('\'') && trimmed.ends_with('\''))
    {
        trimmed[1..trimmed.len() - 1].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        return "(empty / not set)".into();
    }
    let len = value.len();
    if len <= 8 {
        return format!("*** (len={len})");
    }
    let prefix: String = value.chars().take(7).collect();
    let suffix: String = value
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{prefix}***{suffix} (len={len})")
}

fn find_dotenv_upwards() -> Option<PathBuf> {
    env::current_dir()
        .ok()
        .and_then(|cwd| find_dotenv_upwards_from(&cwd))
}

fn find_dotenv_upwards_from(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    for _ in 0..12 {
        let candidate = dir.join(".env");
        if candidate.is_file() {
            return Some(candidate);
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}

fn proxy_mode_label() -> &'static str {
    if env::var("BAIZE_USE_SYSTEM_PROXY").ok().as_deref() == Some("1") {
        "system (BAIZE_USE_SYSTEM_PROXY=1)"
    } else {
        "disabled (set BAIZE_USE_SYSTEM_PROXY=1 to enable)"
    }
}

fn list_dotenv_candidates(start: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dir = start.to_path_buf();
    for _ in 0..12 {
        let candidate = dir.join(".env");
        if candidate.is_file() {
            found.push(candidate);
        }
        let Some(parent) = dir.parent() else {
            break;
        };
        dir = parent.to_path_buf();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn mask_secret_hides_middle() {
        assert_eq!(
            mask_secret("sk-abcdefghijklmnop"),
            "sk-abcd***mnop (len=19)"
        );
    }

    #[test]
    fn mask_secret_empty() {
        assert_eq!(mask_secret(""), "(empty / not set)");
    }

    #[test]
    fn normalize_strips_quotes_and_whitespace() {
        assert_eq!(
            normalize_env_value("  \"sk-test\" \r\n".into()),
            "sk-test"
        );
    }

    #[test]
    fn find_dotenv_finds_workspace_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf();
        let found = find_dotenv_upwards_from(root);
        assert!(found.is_some(), "expected .env under workspace");
    }

    fn find_dotenv_upwards_from(mut dir: PathBuf) -> Option<PathBuf> {
        for _ in 0..12 {
            let candidate = dir.join(".env");
            if candidate.is_file() {
                return Some(candidate);
            }
            dir = dir.parent()?.to_path_buf();
        }
        None
    }
}
