//! Connection -> models -> validation -> binding -> real Codex-style streamed request.
use super::activation_tests::IsolatedHome;
use super::*;
use axum::{
    routing::{get, post},
    Router,
};
use serial_test::serial;
use std::sync::{Arc, Mutex};

const MODEL: &str = "company-alias";
const ANSWER: &str = "OK full journey";

fn event(kind: &str, body: Value) -> String {
    format!("event: {kind}\ndata: {body}\n\n")
}

fn responses_stream() -> String {
    let item = json!({"id":"msg_journey","type":"message","status":"completed","role":"assistant","content":[{"type":"output_text","text":ANSWER,"annotations":[]}]});
    let response = json!({"id":"resp_journey","object":"response","created_at":1,"status":"completed","model":MODEL,"output":[item.clone()],"usage":{"input_tokens":2,"output_tokens":3,"total_tokens":5}});
    let mut pending = response.clone();
    pending["status"] = json!("in_progress");
    pending["output"] = json!([]);
    [
        event("response.created", json!({"type":"response.created","response":pending})),
        event("response.output_item.added", json!({"type":"response.output_item.added","output_index":0,"item":{"id":"msg_journey","type":"message","role":"assistant","status":"in_progress","content":[]}})),
        event("response.content_part.added", json!({"type":"response.content_part.added","item_id":"msg_journey","output_index":0,"content_index":0,"part":{"type":"output_text","text":"","annotations":[]}})),
        event("response.output_text.delta", json!({"type":"response.output_text.delta","item_id":"msg_journey","output_index":0,"content_index":0,"delta":ANSWER})),
        event("response.output_text.done", json!({"type":"response.output_text.done","item_id":"msg_journey","output_index":0,"content_index":0,"text":ANSWER})),
        event("response.output_item.done", json!({"type":"response.output_item.done","output_index":0,"item":item})),
        event("response.completed", json!({"type":"response.completed","response":response})),
    ].concat()
}

fn chat_stream() -> String {
    [
        format!("data: {}\n\n", json!({"id":"chat_journey","model":MODEL,"choices":[{"index":0,"delta":{"role":"assistant","content":ANSWER},"finish_reason":null}]})),
        format!("data: {}\n\n", json!({"id":"chat_journey","model":MODEL,"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":2,"completion_tokens":3,"total_tokens":5}})),
        "data: [DONE]\n\n".into(),
    ].concat()
}

fn messages_stream() -> String {
    [
        event("message_start", json!({"type":"message_start","message":{"id":"msg_journey","type":"message","role":"assistant","model":MODEL,"content":[],"stop_reason":null,"usage":{"input_tokens":2,"output_tokens":0}}})),
        event("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})),
        event("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":ANSWER}})),
        event("content_block_stop", json!({"type":"content_block_stop","index":0})),
        event("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":3}})),
        event("message_stop", json!({"type":"message_stop"})),
    ].concat()
}

struct Gateway {
    base: String,
    requests: Arc<Mutex<Vec<Value>>>,
    server: tokio::task::JoinHandle<()>,
}
impl Gateway {
    async fn start(protocol: &Protocol, completion_tokens_only: bool) -> Self {
        Self::with_options(protocol, completion_tokens_only, false).await
    }
    async fn with_options(
        protocol: &Protocol,
        completion_tokens_only: bool,
        reject_effort: bool,
    ) -> Self {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let observed = requests.clone();
        let suffix = match protocol {
            Protocol::Responses => "/v1/responses",
            Protocol::Chat => "/v1/chat/completions",
            Protocol::Messages => "/v1/messages",
        };
        let protocol = protocol.clone();
        let router = Router::new()
            .route(
                "/v1/models",
                get(|| async { axum::Json(json!({"data":[{"id":MODEL}]})) }),
            )
            .route(
                suffix,
                post(
                    move |headers: http::HeaderMap, axum::Json(body): axum::Json<Value>| {
                        let observed = observed.clone();
                        let protocol = protocol.clone();
                        async move {
                            let authenticated = headers
                                .get("authorization")
                                .is_some_and(|h| h == "Bearer journey-fixture-key")
                                || headers
                                    .get("x-api-key")
                                    .is_some_and(|h| h == "journey-fixture-key");
                            assert!(
                                authenticated,
                                "the real request must use the connection credential"
                            );
                    observed.lock().unwrap().push(body.clone());
                    if reject_effort && (body.get("reasoning").is_some()
                        || body.get("reasoning_effort").is_some()
                        || body.get("thinking").is_some()) {
                        return http::Response::builder()
                            .status(400)
                            .header("content-type", "application/json")
                            .body(axum::body::Body::from(r#"{"error":{"param":"reasoning","message":"reasoning is not supported"}}"#))
                            .unwrap();
                    }
                    if completion_tokens_only && body.get("max_tokens").is_some() {
                        return http::Response::builder()
                            .status(400)
                            .header("content-type", "application/json")
                            .body(axum::body::Body::from(r#"{"error":{"code":"unsupported_parameter","param":"max_tokens","message":"max_tokens is not supported; use max_completion_tokens"}}"#))
                            .unwrap();
                    }
                            let stream = match protocol {
                                Protocol::Responses => responses_stream(),
                                Protocol::Chat => chat_stream(),
                                Protocol::Messages => messages_stream(),
                            };
                            http::Response::builder()
                                .header("content-type", "text/event-stream")
                                .body(axum::body::Body::from(stream))
                                .unwrap()
                        }
                    },
                ),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            base,
            requests,
            server,
        }
    }
}
impl Drop for Gateway {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn assert_client_catalog() {
    let config: toml::Value = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(config["model_provider"].as_str(), Some("custom"));
    assert_eq!(config["model"].as_str(), Some(MODEL));
    assert!(config.get("model_catalog_json").is_some());
    let catalog: Value = serde_json::from_slice(
        &fs::read(crate::codex_config::get_codex_model_catalog_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(catalog["models"][0]["slug"], MODEL);
    assert!(catalog["models"][0]["supported_reasoning_levels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|level| level["effort"] == "high"));
}

async fn run_journey(protocol: Protocol, completion_tokens_only: bool) {
    let _home = IsolatedHome::new();
    let gateway = Gateway::start(&protocol, completion_tokens_only).await;
    let db = Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let connection = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "Journey".into(),
            base_url: gateway.base.clone(),
            api_key: Some("journey-fixture-key".into()),
            protocol: protocol.clone(),
        },
        None,
    )
    .unwrap();
    assert_eq!(
        discover_models(&db, &connection.id, connection.revision)
            .await
            .unwrap()
            .models,
        vec![MODEL]
    );
    let selections = vec![Selection {
        app_id: "codex".into(),
        model_id: MODEL.into(),
        model_fallback_policy: None,
    }];
    let validation =
        validate_selections(&db, &connection.id, connection.revision, selections.clone())
            .await
            .unwrap();
    assert!(validation[0].valid, "{protocol:?}: {validation:?}");
    let requests_per_probe = if completion_tokens_only { 2 } else { 1 };
    assert_eq!(gateway.requests.lock().unwrap().len(), requests_per_probe);
    let run = activate(
        &state,
        "workspace-0-full-journey".into(),
        connection.id,
        connection.revision,
        selections,
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{protocol:?}: {run:?}");
    assert_eq!(
        gateway.requests.lock().unwrap().len(),
        requests_per_probe * 3,
        "reuse direct validation, then exercise standard and high on the final local route"
    );
    assert_client_catalog();
    gateway.requests.lock().unwrap().clear();
    send_client_request(&state, &gateway, &protocol, completion_tokens_only).await;
    restore_client_target(
        &state,
        "codex",
        connection.revision,
        Some(&run.operation_id),
    )
    .await
    .unwrap();
    assert!(!crate::codex_config::get_codex_config_path().exists());
}

async fn send_client_request(
    state: &crate::store::AppState,
    gateway: &Gateway,
    protocol: &Protocol,
    completion_tokens_only: bool,
) {
    let config = state.db.get_proxy_config().await.unwrap();
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/v1/responses", config.listen_port))
        .timeout(Duration::from_secs(5))
        .bearer_auth("cc-switch-proxy")
        .json(&json!({"model":"gpt-6.1-sol","input":"full journey input","stream":true,"max_output_tokens":4096,"reasoning":{"effort":"high"}}))
        .send().await.unwrap();
    let status = response.status();
    let output = response.text().await.unwrap();
    assert!(status.is_success(), "{protocol:?}: {status}: {output}");
    for expected in ["response.output_text.delta", ANSWER, "response.completed"] {
        assert!(
            output.contains(expected),
            "{protocol:?}: missing {expected}: {output}"
        );
    }
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), if completion_tokens_only { 2 } else { 1 });
    let body = requests.last().unwrap();
    if completion_tokens_only {
        assert_eq!(requests[0]["max_tokens"], 4096);
        assert!(body.get("max_tokens").is_none());
        assert_eq!(body["max_completion_tokens"], 4096);
        assert_eq!(body["messages"], requests[0]["messages"]);
        assert_eq!(body["reasoning_effort"], requests[0]["reasoning_effort"]);
    }
    assert_eq!(body["model"], MODEL);
    assert!(body.to_string().contains("full journey input"));
    match protocol {
        Protocol::Responses => assert_eq!(body["reasoning"]["effort"], "high"),
        Protocol::Chat => assert_eq!(body["reasoning_effort"], "high"),
        Protocol::Messages => {
            assert_eq!(body["thinking"]["type"], "enabled");
            assert!(body["thinking"]["budget_tokens"].as_u64().unwrap() > 0);
        }
    }
}

#[tokio::test]
#[serial]
async fn full_codex_user_journey_responses() {
    run_journey(Protocol::Responses, false).await;
}

#[tokio::test]
#[serial]
async fn full_codex_user_journey_chat() {
    run_journey(Protocol::Chat, false).await;
}

#[tokio::test]
#[serial]
async fn full_codex_user_journey_messages() {
    run_journey(Protocol::Messages, false).await;
}

#[tokio::test]
#[serial]
async fn full_codex_user_journey_chat_completion_tokens_gateway() {
    run_journey(Protocol::Chat, true).await;
}

async fn unsupported_effort_journey(protocol: Protocol) {
    let _home = IsolatedHome::new();
    let gateway = Gateway::with_options(&protocol, false, true).await;
    let db = Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    let c = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "Company".into(),
            base_url: gateway.base.clone(),
            api_key: Some("journey-fixture-key".into()),
            protocol,
        },
        None,
    )
    .unwrap();
    let run = activate(
        &state,
        "workspace-0-no-effort".into(),
        c.id,
        c.revision,
        vec![Selection {
            app_id: "codex".into(),
            model_id: MODEL.into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    let live: toml::Value = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .unwrap()
        .parse()
        .unwrap();
    let catalog: Value = serde_json::from_slice(
        &fs::read(crate::codex_config::get_codex_model_catalog_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        catalog["models"][0]["supported_reasoning_levels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|level| level["effort"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["none"]
    );
    assert_eq!(catalog["models"][0]["default_reasoning_level"], "none");
    assert_eq!(
        catalog["models"][0]["supported_reasoning_levels"][0]["description"],
        "Standard mode (provider default)"
    );
    assert_eq!(live["model_reasoning_effort"].as_str(), Some("none"));
    // A restart reprojects the same proven capabilities, rather than reintroducing template defaults.
    state
        .proxy_service
        .stop_with_restore_keep_state()
        .await
        .unwrap();
    state
        .proxy_service
        .set_takeover_for_app("codex", true)
        .await
        .unwrap();
    let catalog: Value = serde_json::from_slice(
        &fs::read(crate::codex_config::get_codex_model_catalog_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        catalog["models"][0]["supported_reasoning_levels"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let proxy = db.get_proxy_config().await.unwrap();
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/v1/responses", proxy.listen_port))
        .bearer_auth("cc-switch-proxy")
        .json(&json!({"model": MODEL, "input": "real input", "stream":true, "reasoning":{"effort":"none"}}))
        .send().await.unwrap();
    assert!(response.status().is_success());
    let output = response.text().await.unwrap();
    assert!(output.contains(ANSWER));
    assert!(output.contains("response.completed"));
    assert!(gateway
        .requests
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .get("reasoning")
        .is_none());
    restore_client_target(&state, "codex", c.revision, Some(&run.operation_id))
        .await
        .unwrap();
    if state.proxy_service.is_running().await {
        state.proxy_service.stop().await.unwrap();
    }
}

#[tokio::test]
#[serial]
async fn full_codex_user_journey_unsupported_effort_keeps_standard_input_working() {
    unsupported_effort_journey(Protocol::Responses).await;
}

#[tokio::test]
#[serial]
async fn high_effort_probe_preserves_external_auth_and_marks_recovery() {
    let _home = IsolatedHome::new();
    let auth_path = crate::codex_config::get_codex_auth_path();
    let external_auth = b"{\"metadata\":\"external-auth-refresh\"}\n";
    let refreshed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let captured_refresh = refreshed.clone();
    let handler_auth_path = auth_path.clone();
    let router = Router::new().route(
        "/v1/responses",
        post(move |axum::Json(body): axum::Json<Value>| {
            let path = handler_auth_path.clone();
            let refreshed = captured_refresh.clone();
            async move {
                if body.pointer("/reasoning/effort").and_then(Value::as_str) == Some("high") {
                    fs::write(path, external_auth).unwrap();
                    refreshed.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                http::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(axum::body::Body::from(responses_stream()))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let c = activation_tests::connection(&db, &base, Protocol::Responses);
    let run = activate(
        &state,
        "workspace-0-external-auth-during-high".into(),
        c.id,
        c.revision,
        vec![Selection {
            app_id: "codex".into(),
            model_id: MODEL.into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert!(refreshed.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(run.state, "needs_recovery", "{run:?}");
    assert_eq!(run.items[0].state, "failed");
    assert!(run.items[0].message.contains("NEEDS_RECOVERY"));
    assert_eq!(fs::read(&auth_path).unwrap(), external_auth);
    let catalog: Value = serde_json::from_slice(
        &fs::read(crate::codex_config::get_codex_model_catalog_path()).unwrap(),
    )
    .unwrap();
    assert!(catalog["models"][0]["supported_reasoning_levels"]
        .as_array()
        .unwrap()
        .iter()
        .all(|level| level["effort"] == "none"));
    state.proxy_service.stop().await.unwrap();
    server.abort();
}
#[tokio::test]
#[serial]
async fn full_codex_user_journey_unsupported_chat_effort_keeps_standard_input_working() {
    unsupported_effort_journey(Protocol::Chat).await;
}
#[tokio::test]
#[serial]
async fn full_codex_user_journey_unsupported_anthropic_thinking_keeps_standard_input_working() {
    unsupported_effort_journey(Protocol::Messages).await;
}
