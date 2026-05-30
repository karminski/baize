use baize_llm::{
    assist_triage_scenario, LlmClient, LlmConfig, ReasoningEffortMode, ThinkingMode,
    TriageSignalsInput,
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
async fn triage_assist_parses_llm_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{
                "message": {
                    "content": "{\"scenario\":\"quick_format\",\"recommended_layer\":2,\"reason\":\"mft mostly intact\"}"
                }
            }]
        })))
        .mount(&server)
        .await;

    let client = LlmClient::new(test_config(&server.uri())).unwrap();
    let signals = TriageSignalsInput {
        boot_valid: true,
        mft_parse_ratio: 0.45,
        mft_sample_count: 512,
        deleted_count: 0,
        recoverable_deleted: 0,
        l1_recoverable_count: 0,
        l2_recoverable_count: 0,
    };
    let out = tokio::task::spawn_blocking(move || assist_triage_scenario(&client, &signals, 3))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out.recommended_layer, 2);
    assert_eq!(out.scenario, "quick_format");
}
