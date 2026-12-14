//! Actual local HTTP bridge regressions for workspace aliases and explicit effort.
use super::*;
use crate::database::Database;
use crate::proxy::{server::ProxyServer, ProxyConfig};
use crate::services::workspace::{save_connection, ConnectionDraft, Protocol};
use axum::{routing::post, Router};
use serial_test::serial;
use std::sync::{Arc, Mutex};

#[test]
fn workspace_effort_fallback_preserves_advanced_and_disabled_conventions() {
    let mut provider = Provider::with_id(
        "opaque-alias".into(),
        "Company".into(),
        serde_json::json!({"config":"model = 'company-alias'\n"}),
        None,
    );
    let request =
        serde_json::json!({"model":"company-alias","input":"hello","reasoning":{"effort":"high"}});
    assert!(resolve_codex_chat_reasoning_config(&provider, &request).is_none());
    provider.settings_config["ccSwitchWorkspace"] = serde_json::json!({"connectionId":"fixture"});
    for (effort, expected) in [("high", Some("high")), ("low", Some("low")), ("none", None)] {
        let mut request = request.clone();
        request["reasoning"]["effort"] = serde_json::json!(effort);
        let config = resolve_codex_chat_reasoning_config(&provider, &request).unwrap();
        let chat = crate::proxy::providers::transform_codex_chat::responses_to_chat_completions_with_reasoning(
            request, Some(&config),
        ).unwrap();
        assert_eq!(
            chat.get("reasoning_effort").and_then(JsonValue::as_str),
            expected
        );
        assert!(
            chat.get("thinking").is_none(),
            "opaque aliases must not invent a vendor toggle"
        );
    }
}

struct IsolatedHome {
    _dir: tempfile::TempDir,
    previous: Option<std::ffi::OsString>,
    previous_codex_home: Option<std::ffi::OsString>,
}
impl IsolatedHome {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        std::env::remove_var("CODEX_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings().unwrap();
        Self {
            _dir: dir,
            previous,
            previous_codex_home,
        }
    }
}
impl Drop for IsolatedHome {
    fn drop(&mut self) {
        match &self.previous {
            Some(previous) => std::env::set_var("CC_SWITCH_TEST_HOME", previous),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        match &self.previous_codex_home {
            Some(previous) => std::env::set_var("CODEX_HOME", previous),
            None => std::env::remove_var("CODEX_HOME"),
        }
        crate::settings::reload_settings().unwrap();
    }
}

async fn workspace_chat_request(reject_effort: bool) -> (http::StatusCode, String, JsonValue) {
    let _home = IsolatedHome::new();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let observed = Arc::new(Mutex::new(None));
    let capture = observed.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: http::HeaderMap, axum::Json(body): axum::Json<JsonValue>| {
            let capture = capture.clone();
            async move {
                assert_eq!(headers["authorization"], "Bearer fixture-company-key");
                *capture.lock().unwrap() = Some(body);
                if reject_effort {
                    return http::Response::builder()
                        .status(400)
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(
                            r#"{"error":{"message":"unsupported reasoning_effort","type":"invalid_request_error"}}"#,
                        ))
                        .unwrap();
                }
                let events = concat!(
                    "data: {\"id\":\"chat_fixture\",\"model\":\"company-alias\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hello from model\"},\"finish_reason\":null}]}\n\n",
                    "data: {\"id\":\"chat_fixture\",\"model\":\"company-alias\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":4,\"total_tokens\":7}}\n\n",
                    "data: [DONE]\n\n"
                );
                http::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(axum::body::Body::from(events))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let upstream_task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let db = Arc::new(Database::memory().unwrap());
    let connection = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "Company".into(),
            base_url: base,
            api_key: Some("fixture-company-key".into()),
            protocol: Protocol::Chat,
        },
        None,
    )
    .unwrap();
    let provider = Provider::with_id(
        "workspace-stream-journey".into(),
        "Company".into(),
        serde_json::json!({"ccSwitchWorkspace":{
            "connectionId":connection.id,"revision":1,"modelId":"company-alias",
            "codexProviderId":"custom"
        }}),
        None,
    );
    db.save_provider("codex", &provider).unwrap();
    db.set_current_provider("codex", &provider.id).unwrap();
    let proxy = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    );
    let info = proxy.start().await.unwrap();
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/v1/responses", info.port))
        .bearer_auth("cc-switch-proxy")
        .json(&serde_json::json!({
            "model":"gpt-6.1-sol","input":"hello","stream":true,
            "reasoning":{"effort":"high"}
        }))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let output = response.text().await.unwrap();
    proxy.stop().await.unwrap();
    upstream_task.abort();
    let body = observed.lock().unwrap().take().expect("upstream request");
    (status, output, body)
}

#[tokio::test]
#[serial]
async fn workspace_alias_explicit_effort_survives_actual_streaming_chat_bridge() {
    let (status, output, upstream) = workspace_chat_request(false).await;
    assert!(status.is_success(), "{status}: {output}");
    assert_eq!(upstream["model"], "company-alias");
    assert_eq!(
        upstream["reasoning_effort"], "high",
        "explicit client effort must not disappear for a company alias"
    );
    assert_eq!(upstream["messages"][0]["content"], "hello");
    assert_eq!(upstream["stream"], true);
    assert!(output.contains("response.output_text.delta"), "{output}");
    assert!(output.contains("hello from model"), "{output}");
    assert!(output.contains("response.completed"), "{output}");
}

#[tokio::test]
#[serial]
async fn workspace_alias_unsupported_effort_is_a_visible_error() {
    let (status, output, upstream) = workspace_chat_request(true).await;
    assert_eq!(upstream["reasoning_effort"], "high");
    assert_eq!(status, http::StatusCode::BAD_REQUEST);
    assert!(output.contains("unsupported reasoning_effort"), "{output}");
    assert!(!output.contains("response.completed"));
}
