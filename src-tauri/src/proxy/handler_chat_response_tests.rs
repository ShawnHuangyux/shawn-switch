//! Exercise the real Chat -> Responses handler, without a network or client.
use super::*;
use crate::database::Database;
use crate::provider::Provider;
use std::sync::Arc;
use tokio::sync::RwLock;

async fn transform_fixture(
    content_type: Option<&str>,
    body: String,
    requested_stream: bool,
) -> Result<axum::response::Response, ProxyError> {
    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id("fixture".into(), "fixture".into(), json!({}), None);
    db.save_provider("hermes", &provider).unwrap();
    db.set_current_provider("hermes", &provider.id).unwrap();
    let state = ProxyState {
        db: db.clone(),
        config: Arc::new(RwLock::new(ProxyConfig {
            enable_logging: false,
            ..ProxyConfig::default()
        })),
        status: Arc::new(RwLock::new(ProxyStatus::default())),
        start_time: Arc::new(RwLock::new(None)),
        current_providers: Arc::new(RwLock::new(Default::default())),
        provider_router: Arc::new(super::super::provider_router::ProviderRouter::new(
            db.clone(),
        )),
        gemini_shadow: Arc::new(Default::default()),
        codex_chat_history: Arc::new(Default::default()),
        app_handle: None,
        failover_manager: Arc::new(super::super::failover_switch::FailoverSwitchManager::new(
            db,
        )),
    };
    let ctx = RequestContext::new(
        &state,
        &json!({"model":"fixture"}),
        &Default::default(),
        AppType::Hermes,
        "Hermes",
        "hermes",
    )
    .await?;
    let mut headers = axum::http::HeaderMap::new();
    if let Some(content_type) = content_type {
        headers.insert("content-type", content_type.parse().unwrap());
    }
    let response =
        super::super::hyper_client::ProxyResponse::buffered(StatusCode::OK, headers, body.into());
    handle_codex_chat_to_responses_transform(
        response,
        &ctx,
        &state,
        requested_stream,
        None,
        Default::default(),
    )
    .await
}

fn chat_json(finish_reason: &str) -> String {
    json!({"id":"chat_fixture","model":"fixture","choices":[{
        "index":0,"message":{"role":"assistant","content":"fixture answer"},
        "finish_reason":finish_reason
    }]})
    .to_string()
}

async fn body_text(response: axum::response::Response) -> String {
    String::from_utf8(
        axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

#[tokio::test]
async fn chat_handler_stream_request_accepts_complete_json_without_fabricated_failure() {
    for media in [
        "application/json",
        "Application/JSON; charset=utf-8",
        "application/vendor+json",
    ] {
        let response = transform_fixture(Some(media), chat_json("stop"), true)
            .await
            .unwrap();
        let body = body_text(response).await;
        let value: Value =
            serde_json::from_str(&body).expect("complete JSON must stay a JSON response");
        assert_eq!(value["status"], "completed");
        assert_eq!(value["output"][0]["content"][0]["text"], "fixture answer");
    }
}

#[tokio::test]
async fn chat_handler_json_incomplete_or_invalid_is_not_completed() {
    let response = transform_fixture(Some("application/json"), chat_json("length"), true)
        .await
        .unwrap();
    let value: Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(value["status"], "incomplete");
    assert!(transform_fixture(
        Some("application/json"),
        "<html>bad gateway</html>".into(),
        true
    )
    .await
    .is_err());
}

fn chat_sse(completed: bool) -> String {
    let chunk = json!({"id":"chat_fixture","model":"fixture","choices":[{
        "index":0,"delta":{"content":"fixture answer"},"finish_reason":null
    }]});
    let mut body = format!("data: {chunk}\n\n");
    if completed {
        body.push_str("data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n");
    }
    body
}

#[tokio::test]
async fn chat_handler_preserves_real_and_unlabeled_sse() {
    for media in [Some("text/event-stream"), None] {
        let response = transform_fixture(media, chat_sse(true), true)
            .await
            .unwrap();
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        let text = body_text(response).await;
        assert!(text.contains("fixture answer"));
        assert!(text.contains("response.completed"));
    }
    // A gateway labeling SSE as JSON still uses the bounded, strict aggregator.
    let response = transform_fixture(Some("application/json"), chat_sse(true), true)
        .await
        .unwrap();
    let value: Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(value["status"], "completed");
    assert!(
        transform_fixture(Some("application/json"), chat_sse(false), true)
            .await
            .is_err()
    );
}
