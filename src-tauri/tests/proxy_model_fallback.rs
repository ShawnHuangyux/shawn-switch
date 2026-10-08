use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use cc_switch_lib::{Database, Provider, ProviderMeta, ProxyService};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapturedAttempt {
    provider: String,
    model: String,
}

type MockScript = dyn Fn(&str) -> (StatusCode, Value) + Send + Sync;

#[derive(Clone)]
struct MockState {
    provider: &'static str,
    script: Arc<MockScript>,
    captured: Arc<Mutex<Vec<CapturedAttempt>>>,
}

async fn mock_messages(State(state): State<MockState>, body: Bytes) -> Response {
    let body: Value = serde_json::from_slice(&body).expect("parse upstream request body");
    let model = body["model"]
        .as_str()
        .expect("upstream request has model")
        .to_string();
    state.captured.lock().await.push(CapturedAttempt {
        provider: state.provider.to_string(),
        model: model.clone(),
    });
    let (status, response) = (state.script)(&model);
    (status, Json(response)).into_response()
}

struct MockUpstream {
    base_url: String,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn spawn_mock(
    provider: &'static str,
    captured: Arc<Mutex<Vec<CapturedAttempt>>>,
    script: impl Fn(&str) -> (StatusCode, Value) + Send + Sync + 'static,
) -> MockUpstream {
    let state = MockState {
        provider,
        script: Arc::new(script),
        captured,
    };
    let app = Router::new()
        .route("/v1/messages", post(mock_messages))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind mock upstream");
    let addr = listener.local_addr().expect("mock upstream address");
    let handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve mock upstream");
    });
    MockUpstream {
        base_url: format!("http://{addr}"),
        handle,
    }
}

/// 降级链已升为 app 级全局阶梯，Provider 侧只声明是否参与。
fn provider(id: &str, sort_index: usize, base_url: &str, primary: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        id.to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": base_url,
                "ANTHROPIC_AUTH_TOKEN": format!("{id}-secret"),
                "ANTHROPIC_MODEL": primary
            }
        }),
        None,
    );
    provider.sort_index = Some(sort_index);
    provider.in_failover_queue = true;
    provider.meta = Some(ProviderMeta {
        model_fallback_enabled: Some(true),
        ..ProviderMeta::default()
    });
    provider
}

/// 构造 app 级全局阶梯。
fn ladder(chains: &[(&str, &[&str])]) -> cc_switch_lib::ModelFallbackPolicy {
    serde_json::from_value(json!({
        "enabled": !chains.is_empty(),
        "chains": chains
            .iter()
            .map(|(primary, fallbacks)| json!({
                "primaryModel": primary,
                "fallbackModels": fallbacks,
            }))
            .collect::<Vec<_>>(),
    }))
    .expect("valid model fallback ladder")
}

async fn start_proxy(db: Arc<Database>, chains: &[(&str, &[&str])]) -> (ProxyService, u16) {
    start_proxy_for_app(db, "claude", chains).await
}

async fn start_proxy_for_app(
    db: Arc<Database>,
    app_type: &str,
    chains: &[(&str, &[&str])],
) -> (ProxyService, u16) {
    start_proxy_for_app_with_options(db, app_type, chains, 2, true).await
}

async fn start_proxy_for_app_with_options(
    db: Arc<Database>,
    app_type: &str,
    chains: &[(&str, &[&str])],
    max_ladder_depth: u32,
    auto_failover_enabled: bool,
) -> (ProxyService, u16) {
    let mut global = db
        .get_global_proxy_config()
        .await
        .expect("read global proxy config");
    global.listen_address = "127.0.0.1".to_string();
    global.listen_port = 0;
    global.enable_logging = false;
    db.update_global_proxy_config(global)
        .await
        .expect("configure ephemeral proxy port");

    let mut app = db
        .get_proxy_config_for_app(app_type)
        .await
        .expect("read app proxy config");
    app.auto_failover_enabled = auto_failover_enabled;
    app.max_retries = 3;
    app.max_ladder_depth = max_ladder_depth;
    app.max_total_attempts = 9;
    app.model_fallback_ladder = ladder(chains);
    app.non_streaming_timeout = 10;
    app.streaming_first_byte_timeout = 2;
    db.update_proxy_config_for_app(app)
        .await
        .expect("enable failover");

    let proxy = ProxyService::new(db);
    let info = proxy.start().await.expect("start test proxy");
    (proxy, info.port)
}

async fn send_request(port: u16) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "client-alias",
            "max_tokens": 32,
            "messages": [{"role": "user", "content": "test"}],
            "stream": false
        }))
        .send()
        .await
        .expect("send proxy request")
}

async fn send_streaming_request(port: u16) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "client-alias",
            "max_tokens": 32,
            "messages": [{"role": "user", "content": "test"}],
            "stream": true
        }))
        .send()
        .await
        .expect("send streaming proxy request")
}

async fn spawn_anthropic_sse_mock(
    captured: Arc<Mutex<Vec<CapturedAttempt>>>,
    unknown_error: bool,
) -> MockUpstream {
    async fn handler(
        State((captured, unknown_error)): State<(Arc<Mutex<Vec<CapturedAttempt>>>, bool)>,
        body: Bytes,
    ) -> Response {
        let body: Value = serde_json::from_slice(&body).expect("parse upstream request body");
        let model = body["model"].as_str().expect("upstream request has model");
        captured.lock().await.push(CapturedAttempt {
            provider: "sse".to_string(),
            model: model.to_string(),
        });
        let payload = if model == "bad-model" {
            let error_type = if unknown_error {
                "future_error"
            } else {
                "not_found_error"
            };
            format!(
                "event: error\ndata: {{\"type\":\"error\",\"error\":{{\"type\":\"{error_type}\",\"message\":\"model not found\"}}}}\n\n"
            )
        } else {
            concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_test\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"good-model\",\"content\":[],\"stop_reason\":null,\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n"
            )
            .to_string()
        };
        Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream")
            .body(axum::body::Body::from(payload))
            .expect("build SSE response")
    }

    let app = Router::new()
        .route("/v1/messages", post(handler))
        .with_state((captured, unknown_error));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind SSE mock upstream");
    let addr = listener.local_addr().expect("SSE mock upstream address");
    let handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve SSE mock upstream");
    });
    MockUpstream {
        base_url: format!("http://{addr}"),
        handle,
    }
}

async fn send_codex_request(port: u16, model: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/responses"))
        .json(&json!({
            "model": model,
            "input": [{
                "role": "user",
                "content": [{"type": "input_text", "text": "test"}]
            }],
            "stream": false
        }))
        .send()
        .await
        .expect("send Codex proxy request")
}

fn model_error() -> (StatusCode, Value) {
    (
        StatusCode::BAD_REQUEST,
        json!({"error": {"code": "model_not_found", "message": "model not found"}}),
    )
}

fn success(model: &str) -> (StatusCode, Value) {
    (
        StatusCode::OK,
        json!({
            "id": "msg_test",
            "type": "message",
            "role": "assistant",
            "model": model,
            "content": [{"type": "text", "text": "ok"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1, "output_tokens": 1}
        }),
    )
}

#[tokio::test]
async fn zero_ladder_depth_disables_model_fallback() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let p1 = spawn_mock("p1", captured.clone(), |_| model_error()).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    db.save_provider("claude", &provider("p1", 1, &p1.base_url, "p1-m1"))
        .expect("save provider");
    db.set_current_provider("claude", "p1").expect("select p1");
    let (proxy, port) =
        start_proxy_for_app_with_options(db, "claude", &[("p1-m1", &["p1-m2"])], 0, true).await;
    let response = send_request(port).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![CapturedAttempt {
            provider: "p1".into(),
            model: "p1-m1".into()
        }]
    );
}

/// 只有一家 Provider 时，模型主序退化为在这一家里逐档下探。
#[tokio::test]
async fn single_provider_descends_the_ladder_in_place() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let p1 = spawn_mock("p1", captured.clone(), |model| match model {
        "p1-m1" => model_error(),
        "p1-m2" => success(model),
        other => panic!("unexpected p1 model: {other}"),
    })
    .await;
    let db = Arc::new(Database::memory().expect("memory database"));
    db.save_provider("claude", &provider("p1", 1, &p1.base_url, "p1-m1"))
        .expect("save provider");
    db.set_current_provider("claude", "p1").expect("select p1");

    let (proxy, port) = start_proxy(db, &[("p1-m1", &["p1-m2"])]).await;
    let response = send_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "p1".into(),
                model: "p1-m1".into()
            },
            CapturedAttempt {
                provider: "p1".into(),
                model: "p1-m2".into()
            },
        ]
    );
}

/// 广度优先的核心断言：primary 在 p1 失败后先去 **p2 的 primary**，
/// 而不是在 p1 内部先降级到更差的模型。
#[tokio::test]
async fn model_error_sweeps_the_next_provider_before_descending() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let p1 = spawn_mock("p1", captured.clone(), |model| match model {
        "p1-m1" => model_error(),
        other => panic!("p1 must not be asked for {other} before p2's primary"),
    })
    .await;
    let p2 = spawn_mock("p2", captured.clone(), success).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    for provider in [
        provider("p1", 1, &p1.base_url, "p1-m1"),
        provider("p2", 2, &p2.base_url, "p2-m1"),
    ] {
        db.save_provider("claude", &provider)
            .expect("save provider");
    }
    db.set_current_provider("claude", "p1").expect("select p1");

    let (proxy, port) = start_proxy(db, &[("p1-m1", &["p1-m2"])]).await;
    let response = send_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "p1".into(),
                model: "p1-m1".into()
            },
            CapturedAttempt {
                provider: "p2".into(),
                model: "p2-m1".into()
            },
        ]
    );
}

/// 整档 Provider 都对同一个模型报模型级错误后，才下探到阶梯的下一档。
#[tokio::test]
async fn ladder_descends_only_after_every_provider_rejected_the_model() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let p1 = spawn_mock("p1", captured.clone(), |model| match model {
        "p1-m1" => model_error(),
        "shared-m2" => success(model),
        other => panic!("unexpected p1 model: {other}"),
    })
    .await;
    let p2 = spawn_mock("p2", captured.clone(), |model| match model {
        "p1-m1" => model_error(),
        other => panic!("unexpected p2 model: {other}"),
    })
    .await;
    let db = Arc::new(Database::memory().expect("memory database"));
    for provider in [
        provider("p1", 1, &p1.base_url, "p1-m1"),
        provider("p2", 2, &p2.base_url, "p1-m1"),
    ] {
        db.save_provider("claude", &provider)
            .expect("save provider");
    }
    db.set_current_provider("claude", "p1").expect("select p1");

    let (proxy, port) = start_proxy(db, &[("p1-m1", &["shared-m2"])]).await;
    let response = send_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "p1".into(),
                model: "p1-m1".into()
            },
            CapturedAttempt {
                provider: "p2".into(),
                model: "p1-m1".into()
            },
            CapturedAttempt {
                provider: "p1".into(),
                model: "shared-m2".into()
            },
        ]
    );
}

#[tokio::test]
async fn provider_error_moves_to_the_next_provider_in_the_same_tier() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let p1 = spawn_mock("p1", captured.clone(), |_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": {"message": "provider down"}}),
        )
    })
    .await;
    let p2 = spawn_mock("p2", captured.clone(), success).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    for provider in [
        provider("p1", 1, &p1.base_url, "p1-m1"),
        provider("p2", 2, &p2.base_url, "p2-m1"),
    ] {
        db.save_provider("claude", &provider)
            .expect("save provider");
    }
    db.set_current_provider("claude", "p1").expect("select p1");

    let (proxy, port) = start_proxy(db, &[("p1-m1", &["p1-m2"])]).await;
    let response = send_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "p1".into(),
                model: "p1-m1".into()
            },
            CapturedAttempt {
                provider: "p2".into(),
                model: "p2-m1".into()
            },
        ]
    );
}

#[tokio::test]
async fn exhausted_model_chain_does_not_mark_provider_unhealthy() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let p1 = spawn_mock("p1", captured.clone(), |_| model_error()).await;
    let p2 = spawn_mock("p2", captured.clone(), success).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    for provider in [
        provider("p1", 1, &p1.base_url, "p1-m1"),
        provider("p2", 2, &p2.base_url, "p2-m1"),
    ] {
        db.save_provider("claude", &provider)
            .expect("save provider");
    }
    db.set_current_provider("claude", "p1").expect("select p1");

    let (proxy, port) = start_proxy(db.clone(), &[("p1-m1", &["p1-m2"])]).await;
    let response = send_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);

    let health = db
        .get_provider_health("p1", "claude")
        .await
        .expect("read p1 provider health");
    assert!(
        health.is_healthy,
        "model errors must not poison provider health"
    );
    assert_eq!(health.consecutive_failures, 0);
    assert!(health.last_failure_at.is_none());

    proxy.stop().await.expect("stop test proxy");
    // 广度优先：p1 的模型级错误直接把请求交给 p2 的 primary，
    // 根本没走到 p1-m2 这一档。
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "p1".into(),
                model: "p1-m1".into()
            },
            CapturedAttempt {
                provider: "p2".into(),
                model: "p2-m1".into()
            },
        ]
    );
}

#[tokio::test]
async fn codex_fallback_not_in_catalog_is_restored_after_transform() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let upstream = spawn_mock("codex", captured.clone(), |model| match model {
        "catalog-primary" => model_error(),
        "fallback-outside-catalog" => success(model),
        other => panic!("unexpected Codex upstream model: {other}"),
    })
    .await;

    let mut provider = Provider::with_id(
        "codex-p1".to_string(),
        "codex-p1".to_string(),
        json!({
            "base_url": upstream.base_url,
            "model": "catalog-primary",
            "auth": {"OPENAI_API_KEY": "codex-secret"},
            "modelCatalog": {
                "models": [{"model": "catalog-primary"}]
            }
        }),
        None,
    );
    provider.sort_index = Some(1);
    provider.in_failover_queue = true;
    provider.meta = Some(ProviderMeta {
        api_format: Some("anthropic".to_string()),
        model_fallback_enabled: Some(true),
        ..ProviderMeta::default()
    });

    let db = Arc::new(Database::memory().expect("memory database"));
    db.save_provider("codex", &provider)
        .expect("save Codex provider");
    db.set_current_provider("codex", "codex-p1")
        .expect("select Codex provider");

    let (proxy, port) = start_proxy_for_app(
        db,
        "codex",
        &[("catalog-primary", &["fallback-outside-catalog"])],
    )
    .await;
    let response = send_codex_request(port, "catalog-primary").await;
    assert_eq!(response.status(), StatusCode::OK);
    proxy.stop().await.expect("stop test proxy");

    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "codex".into(),
                model: "catalog-primary".into()
            },
            CapturedAttempt {
                provider: "codex".into(),
                model: "fallback-outside-catalog".into()
            },
        ],
        "the route override must win even when the Codex catalog transform does not recognize it"
    );
}

#[tokio::test]
async fn anthropic_200_sse_not_found_falls_back_to_next_model() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let upstream = spawn_anthropic_sse_mock(captured.clone(), false).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    db.save_provider(
        "claude",
        &provider("sse", 1, &upstream.base_url, "bad-model"),
    )
    .expect("save provider");
    db.set_current_provider("claude", "sse")
        .expect("select provider");

    let (proxy, port) = start_proxy(db, &[("bad-model", &["good-model"])]).await;
    let response = send_streaming_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.text().await.expect("read successful stream");
    assert!(body.contains("\"text\":\"ok\""));
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "sse".into(),
                model: "bad-model".into(),
            },
            CapturedAttempt {
                provider: "sse".into(),
                model: "good-model".into(),
            },
        ]
    );
}

#[tokio::test]
async fn anthropic_model_fallback_primes_sse_when_auto_failover_is_disabled() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let upstream = spawn_anthropic_sse_mock(captured.clone(), false).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    db.save_provider(
        "claude",
        &provider("sse", 1, &upstream.base_url, "bad-model"),
    )
    .expect("save provider");
    db.set_current_provider("claude", "sse")
        .expect("select provider");

    let (proxy, port) =
        start_proxy_for_app_with_options(db, "claude", &[("bad-model", &["good-model"])], 2, false)
            .await;
    let response = send_streaming_request(port).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.text().await.expect("read successful stream");
    assert!(body.contains("\"text\":\"ok\""));
    proxy.stop().await.expect("stop test proxy");
    assert_eq!(
        *captured.lock().await,
        vec![
            CapturedAttempt {
                provider: "sse".into(),
                model: "bad-model".into(),
            },
            CapturedAttempt {
                provider: "sse".into(),
                model: "good-model".into(),
            },
        ]
    );
}

#[tokio::test]
async fn anthropic_200_sse_unknown_error_remains_bad_gateway() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let upstream = spawn_anthropic_sse_mock(captured, true).await;
    let db = Arc::new(Database::memory().expect("memory database"));
    db.save_provider(
        "claude",
        &provider("sse", 1, &upstream.base_url, "bad-model"),
    )
    .expect("save provider");
    db.set_current_provider("claude", "sse")
        .expect("select provider");

    let (proxy, port) = start_proxy(db, &[("bad-model", &["unused-model"])]).await;
    let response = send_streaming_request(port).await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    proxy.stop().await.expect("stop test proxy");
}
