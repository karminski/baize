use crate::error::{LlmError, Result};
use crate::LlmClient;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum ChatMessage {
    System { content: String },
    User { content: String },
    Assistant {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_calls: Option<Vec<ToolCall>>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionDefinition,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

impl ToolDefinition {
    pub fn new(name: impl Into<String>, description: impl Into<String>, parameters: Value) -> Self {
        Self {
            kind: "function".into(),
            function: FunctionDefinition {
                name: name.into(),
                description: description.into(),
                parameters,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatCompletion {
    pub message: AssistantMessage,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AssistantMessage {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Deserialize)]
struct ToolsChatResponse {
    choices: Vec<ToolsChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ToolsChatChoice {
    message: ToolsRawMessage,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ToolsRawMessage {
    content: Option<String>,
    tool_calls: Option<Vec<ToolCall>>,
}

impl LlmClient {
    pub async fn chat_with_tools(
        &self,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<ChatCompletion> {
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            match self.chat_with_tools_once(messages, tools).await {
                Ok(r) => return Ok(r),
                Err(e) if attempt < self.config().retry_times && crate::client::is_retriable(&e) => {
                    tokio::time::sleep(Duration::from_secs(self.config().retry_delay_secs)).await;
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn chat_with_tools_once(
        &self,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<ChatCompletion> {
        let cfg = self.config();
        let api_messages: Vec<Value> = messages.iter().map(message_to_json).collect();
        let mut body = json!({
            "model": cfg.model_name,
            "temperature": cfg.temperature,
            "top_p": cfg.top_p,
            "max_tokens": cfg.max_tokens,
            "messages": api_messages,
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
            body["tool_choice"] = json!("auto");
        }
        cfg.merge_chat_body_extras(&mut body);
        if cfg.use_top_level_reasoning_effort() {
            if let Some(ref effort) = cfg.reasoning_effort {
                body["reasoning_effort"] = json!(effort.to_lowercase());
            }
        }

        let text = self.post_chat_json(body).await?;
        let parsed: ToolsChatResponse =
            serde_json::from_str(&text).map_err(|e| LlmError::Parse(e.to_string()))?;
        let choice = parsed
            .choices
            .first()
            .ok_or_else(|| LlmError::Parse("empty LLM response".into()))?;
        Ok(ChatCompletion {
            message: AssistantMessage {
                content: choice.message.content.clone(),
                tool_calls: choice.message.tool_calls.clone().unwrap_or_default(),
            },
            finish_reason: choice.finish_reason.clone(),
        })
    }
}

fn message_to_json(msg: &ChatMessage) -> Value {
    match msg {
        ChatMessage::System { content } => json!({ "role": "system", "content": content }),
        ChatMessage::User { content } => json!({ "role": "user", "content": content }),
        ChatMessage::Assistant {
            content,
            tool_calls,
        } => {
            let mut v = json!({ "role": "assistant" });
            if let Some(c) = content {
                v["content"] = json!(c);
            }
            if let Some(tc) = tool_calls {
                if !tc.is_empty() {
                    v["tool_calls"] = json!(tc);
                }
            }
            v
        }
        ChatMessage::Tool {
            tool_call_id,
            content,
        } => json!({
            "role": "tool",
            "tool_call_id": tool_call_id,
            "content": content,
        }),
    }
}

pub fn block_on_chat_with_tools(
    client: &LlmClient,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
) -> Result<ChatCompletion> {
    crate::client::block_on_async(client.chat_with_tools(messages, tools))
}
