use baize_llm::{
    suggest_layer2_path, LlmClient, LlmConfig, PathAssistInput, ReasoningEffortMode, ThinkingMode,
};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(base_url: &str) -> LlmConfig {
    LlmConfig {
        api_key: "test-key".into(),
        base_url: base_url.to_string(),
        model_name: "test-model".into(),
        thinking_mode: ThinkingMode::Off,
        reasoning_effort: None,
        reasoning_effort_mode: ReasoningEffortMode::Auto,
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
async fn path_assist_parses_suggestion_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{
                "message": {
                    "content": "{\"suggested_path\":\"docs/finance/report.txt\",\"suggested_file_name\":\"report.txt\",\"confidence\":0.82,\"reason\":\"finance keywords\"}"
                }
            }]
        })))
        .mount(&server)
        .await;

    let client = LlmClient::new(test_config(&server.uri())).unwrap();
    let input = PathAssistInput {
        file_name: "report.txt".into(),
        current_path: "\\_flat\\report.txt".into(),
        path_confidence: "flat".into(),
        flat_reason: Some("missing parent".into()),
        content_sample: "finance forecast revenue".into(),
        neighbor_names: vec!["invoice.txt".into()],
    };

    let out = tokio::task::spawn_blocking(move || suggest_layer2_path(&client, &input))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out.suggested_file_name, "report.txt");
    assert!(out.suggested_path.contains("finance"));
    assert_eq!(out.confidence, 0.82);
}
