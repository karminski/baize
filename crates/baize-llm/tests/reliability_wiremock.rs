use baize_llm::{
    correct_file_type, review_blob_quality, LlmClient, LlmConfig, ReasoningEffortMode,
    RecoveredBlob, ThinkingMode, TypeCorrectionInput,
};
use serde_json::json;
use std::path::PathBuf;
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
async fn type_correction_uses_llm_for_ambiguous_text() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{
                "message": {
                    "content": "{\"corrected_file_type\":\"log\",\"corrected_extension\":\"log\",\"confidence\":0.88,\"reason\":\"timestamped log lines\"}"
                }
            }]
        })))
        .mount(&server)
        .await;

    let client = LlmClient::new(test_config(&server.uri())).unwrap();
    let input = TypeCorrectionInput {
        extension: "txt".into(),
        file_type: "text".into(),
        data: b"2026-05-26 INFO start\n2026-05-26 ERROR failed\n".to_vec(),
    };
    let out = tokio::task::spawn_blocking(move || correct_file_type(&client, &input))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(out.corrected_file_type, "log");
    assert_eq!(out.corrected_extension, "log");
}

#[tokio::test]
async fn quality_review_parses_structured_response() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{
                "message": {
                    "content": "{\"is_real_file\":true,\"score\":72,\"reason\":\"readable log fragment\",\"recommended_action\":\"keep\"}"
                }
            }]
        })))
        .mount(&server)
        .await;

    let client = LlmClient::new(test_config(&server.uri())).unwrap();
    let blob = RecoveredBlob {
        carve_id: 0x5000,
        path: "\\carved\\Recovered_0001.txt".into(),
        output_path: PathBuf::from("Recovered_0001.txt"),
        extension: "txt".into(),
        file_type: "text".into(),
        data: b"2026-05-26 INFO recovered text\n".to_vec(),
        integrity: "unknown".into(),
        quality_score: Some(60),
        quality_reason: Some("heuristic text".into()),
        source: "text_like".into(),
        corrected_file_type: None,
        corrected_extension: None,
        llm_summary: None,
    };
    let out = tokio::task::spawn_blocking(move || review_blob_quality(&client, &blob))
        .await
        .unwrap()
        .unwrap();

    assert!(out.is_real_file);
    assert_eq!(out.score, 72);
    assert_eq!(out.recommended_action, "keep");
}
