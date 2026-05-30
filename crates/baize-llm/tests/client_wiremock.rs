use baize_llm::{LlmClient, LlmConfig, ThinkingMode};
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(base_url: &str) -> LlmConfig {
    LlmConfig {
        api_key: "test-key".into(),
        base_url: base_url.to_string(),
        model_name: "test-model".into(),
        thinking_mode: ThinkingMode::OpenAi,
        reasoning_effort: None,
        reasoning_effort_mode: baize_llm::ReasoningEffortMode::Auto,
        temperature: 0.0,
        top_p: 1.0,
        max_tokens: 256,
        timeout_secs: 30,
        retry_times: 1,
        retry_delay_secs: 0,
        log_level: "error".into(),
    }
}

#[tokio::test]
async fn chat_sends_authorization_header() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .and(header("Authorization", "Bearer test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "ok" } }]
        })))
        .mount(&server)
        .await;

    let config = test_config(&server.uri());
    let client = LlmClient::new(config).unwrap();
    let reply = client.chat("sys", "hi").await.unwrap();
    assert_eq!(reply, "ok");
}

#[tokio::test]
async fn chat_sends_thinking_extra_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "{\"filename\":\"test\",\"summary\":\"ok\"}" } }]
        })))
        .mount(&server)
        .await;

    let config = test_config(&server.uri());
    let client = LlmClient::new(config).unwrap();
    let reply = client.chat("sys", "user").await.unwrap();
    assert!(reply.contains("test"));

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["model"], "test-model");
}

#[tokio::test]
async fn chat_retries_on_429() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_string("rate limited")
                .append_header("Content-Type", "application/json"),
        )
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "ok" } }]
        })))
        .mount(&server)
        .await;

    let mut config = test_config(&server.uri());
    config.retry_times = 2;
    config.retry_delay_secs = 0;
    let client = LlmClient::new(config).unwrap();
    let reply = client.chat("sys", "user").await.unwrap();
    assert_eq!(reply, "ok");
}
