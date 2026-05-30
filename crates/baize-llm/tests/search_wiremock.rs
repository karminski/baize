use baize_llm::{
    parse_search_profile, rank_feature_hits_batch, FeatureHitCard, LlmClient, LlmConfig,
    ThinkingMode,
};
use serde_json::json;
use wiremock::matchers::{method, path};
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
        max_tokens: 512,
        timeout_secs: 30,
        retry_times: 1,
        retry_delay_secs: 0,
        log_level: "error".into(),
    }
}

#[tokio::test]
async fn parse_search_profile_returns_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "{\"description\":\"contract\",\"doc_kinds\":[\"合同\"],\"must_contain\":[\"13811223344\"],\"should_contain\":[],\"extensions\":[\"pdf\"]}" } }]
        })))
        .mount(&server)
        .await;

    let client = LlmClient::new(test_config(&server.uri())).unwrap();
    let profile = tokio::task::spawn_blocking(move || {
        parse_search_profile(&client, "合同 13811223344", None)
    })
    .await
    .unwrap()
    .unwrap();
    assert!(profile.must_contain.contains(&"13811223344".to_string()));
    assert!(profile.extensions.contains(&"pdf".to_string()));
}

#[tokio::test]
async fn rank_feature_hits_batch_returns_scores() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "[{\"mft_index\":5,\"score\":0.95,\"reason\":\"phone match\"}]" } }]
        })))
        .mount(&server)
        .await;

    let client = LlmClient::new(test_config(&server.uri())).unwrap();
    let cards = vec![FeatureHitCard {
        mft_index: 5,
        path: r"\a.pdf".into(),
        size: 1000,
        ext: "pdf".into(),
        evidence: "byte_hit:13811223344@0x10".into(),
        snippet: "…".into(),
    }];
    let ranked = tokio::task::spawn_blocking(move || {
        rank_feature_hits_batch(&client, &cards, "contract + phone")
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].mft_index, 5);
    assert!(ranked[0].score > 0.5);
}
