use super::tests::test_forwarder;
use super::*;
use axum::{body::Body, routing::post, Json, Router};
use http::{HeaderMap, StatusCode};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub(super) fn policy() -> crate::provider::ModelFallbackPolicy {
    serde_json::from_value(json!({"enabled":true,"chains":[{
        "primaryModel":"m1","fallbackModels":["m2"]
    }]}))
    .unwrap()
}

pub(super) fn provider() -> Provider {
    let mut provider = Provider::with_id("fixture".into(), "fixture".into(), json!({}), None);
    provider.meta = Some(crate::provider::ProviderMeta {
        model_fallback_enabled: Some(true),
        ..Default::default()
    });
    provider
}

async fn assert_semantic_prefix_limit(wire: &str) {
    let forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    let padding = "x".repeat(MAX_PRIME_BYTES);
    let metadata = match wire {
        "anthropic" => format!(
            "event: message_start\ndata: {}\n\n",
            json!({
                "type":"message_start", "message":{"content":[]}, "padding":padding
            })
        ),
        "chat" => format!(
            "data: {}\n\n",
            json!({
                "choices":[{"delta":{"role":"assistant"},"finish_reason":null}], "padding":padding
            })
        ),
        "responses" => format!(
            "event: response.created\ndata: {}\n\n",
            json!({
                "type":"response.created", "response":{"status":"in_progress","output":[]}, "padding":padding
            })
        ),
        _ => unreachable!(),
    };
    for prefix in [format!(": {padding}\n\n"), metadata] {
        let first =
            futures::stream::once(async move { Ok::<Bytes, std::io::Error>(Bytes::from(prefix)) });
        let response = ProxyResponse::streamed(
            StatusCode::OK,
            HeaderMap::new(),
            first.chain(futures::stream::pending()),
        );
        let timeout = Duration::from_secs(1);
        let result = match wire {
            "anthropic" => {
                forwarder
                    .validate_anthropic_stream_start(response, timeout)
                    .await
            }
            "chat" => {
                forwarder
                    .validate_chat_stream_start(response, timeout)
                    .await
            }
            "responses" => {
                forwarder
                    .validate_responses_stream_start(response, timeout)
                    .await
            }
            _ => unreachable!(),
        };
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!(
                "{wire}: oversized comments or metadata must not commit an output-free stream"
            ),
        };
        assert!(
            matches!(error, ProxyError::ResponseBodyTooLarge(limit) if limit == MAX_PRIME_BYTES)
        );
        assert!(
            matches!(
                forwarder.classify_failure_scope(&error, &provider()),
                FailureScope::Request
            ),
            "prefix size is neither model latency nor provider availability evidence"
        );
    }
}

#[tokio::test]
async fn latency_semantic_prefix_limit_anthropic_rejects_output_free_streams() {
    assert_semantic_prefix_limit("anthropic").await;
}

#[tokio::test]
async fn latency_semantic_prefix_limit_chat_rejects_output_free_streams() {
    assert_semantic_prefix_limit("chat").await;
}

#[tokio::test]
async fn latency_semantic_prefix_limit_responses_rejects_output_free_streams() {
    assert_semantic_prefix_limit("responses").await;
}

async fn assert_nonstream_zero_legacy_timeout_waits_for_full_body(chat: bool) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let received = Arc::new(AtomicUsize::new(0));
    let capture = received.clone();
    let app = Router::new().route(
        if chat {
            "/v1/chat/completions"
        } else {
            "/v1/messages"
        },
        post(move |Json(body): Json<Value>| {
            capture.fetch_add(1, Ordering::SeqCst);
            assert_eq!(body["model"], "m1");
            async {
                let first = futures::stream::once(async {
                    Ok::<Bytes, std::io::Error>(Bytes::from_static(b"{\"content\":"))
                });
                http::Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "application/json")
                    .body(Body::from_stream(first.chain(futures::stream::pending())))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = provider();
    if chat {
        provider.meta.as_mut().unwrap().api_format = Some("openai_chat".into());
    }
    provider.settings_config = json!({"env": {
        "ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"
    }});
    let mut forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    let mut permit = None;
    let adapter = get_adapter(&AppType::Claude).unwrap();
    let result = tokio::time::timeout(
        Duration::from_millis(500),
        forwarder.forward(
            &AppType::Claude,
            &http::Method::POST,
            &provider,
            "/v1/messages",
            &json!({"model":"m1","stream":false,"messages":[]}),
            &HeaderMap::new(),
            &Extensions::new(),
            adapter.as_ref(),
            None,
            &mut permit,
            None,
        ),
    )
    .await;
    server.abort();
    assert_eq!(received.load(Ordering::SeqCst), 1);
    assert!(
        result.is_err(),
        "receiving only headers/partial JSON must not be recorded as a latency success"
    );
}

#[tokio::test]
async fn latency_nonstream_zero_legacy_timeout_waits_for_full_body() {
    assert_nonstream_zero_legacy_timeout_waits_for_full_body(false).await;
}

#[tokio::test]
async fn latency_nonstream_chat_zero_legacy_timeout_waits_for_full_body() {
    assert_nonstream_zero_legacy_timeout_waits_for_full_body(true).await;
}

#[test]
fn latency_route_keys_isolate_models_profiles_connections_and_policy() {
    let provider = provider();
    let ladder = policy();
    let body = json!({"model":"m1"});
    let key = latency_route_key(
        &provider,
        &ladder,
        "claude",
        "m1",
        &body,
        true,
        "/v1/messages",
    );
    assert_eq!(
        key,
        latency_route_key(
            &provider,
            &ladder,
            "claude",
            "m1",
            &body,
            true,
            "/v1/messages"
        )
    );
    assert_ne!(
        key,
        latency_route_key(
            &provider,
            &ladder,
            "codex",
            "m1",
            &body,
            true,
            "/v1/messages"
        )
    );
    assert_ne!(
        key,
        latency_route_key(
            &provider,
            &ladder,
            "claude",
            "m2",
            &body,
            true,
            "/v1/messages"
        )
    );
    assert_ne!(
        key,
        latency_route_key(
            &provider,
            &ladder,
            "claude",
            "m1",
            &body,
            false,
            "/v1/messages"
        )
    );
    assert_ne!(
        key,
        latency_route_key(
            &provider,
            &ladder,
            "claude",
            "m1",
            &json!({"reasoning":{"effort":"high"}}),
            true,
            "/v1/messages"
        )
    );
    let mut changed = provider.clone();
    changed.settings_config = json!({"base_url":"https://changed.invalid"});
    assert_ne!(
        key,
        latency_route_key(
            &changed,
            &ladder,
            "claude",
            "m1",
            &body,
            true,
            "/v1/messages"
        )
    );
    let mut changed = provider.clone();
    changed.id = "other-connection".into();
    assert_ne!(
        key,
        latency_route_key(
            &changed,
            &ladder,
            "claude",
            "m1",
            &body,
            true,
            "/v1/messages"
        )
    );
    let mut changed = provider.clone();
    changed.meta.as_mut().unwrap().api_format = Some("openai_responses".into());
    assert_ne!(
        key,
        latency_route_key(
            &changed,
            &ladder,
            "claude",
            "m1",
            &body,
            true,
            "/v1/messages"
        )
    );
    let mut changed_ladder = ladder.clone();
    changed_ladder.chains[0].fallback_models = vec!["m3".into()];
    assert_ne!(
        key,
        latency_route_key(
            &provider,
            &changed_ladder,
            "claude",
            "m1",
            &body,
            true,
            "/v1/messages"
        )
    );
    // Prompt content must not split health for the same model/profile.
    assert_eq!(
        key,
        latency_route_key(
            &provider,
            &ladder,
            "claude",
            "m1",
            &json!({"messages":[{"role":"user","content":"other prompt"}]}),
            true,
            "/v1/messages"
        )
    );
}

#[test]
fn latency_route_key_is_stable_across_json_and_header_map_order() {
    let mut first = provider();
    first.settings_config =
        serde_json::from_str(r#"{"env":{"base":"fixture","nested":{"a":1,"b":2}},"model":"m1"}"#)
            .unwrap();
    first.meta.as_mut().unwrap().local_proxy_request_overrides =
        Some(crate::provider::LocalProxyRequestOverrides {
            headers: std::collections::HashMap::from([
                ("X-A".into(), "1".into()),
                ("X-B".into(), "2".into()),
                ("X-C".into(), "3".into()),
            ]),
            body: Some(json!({"a":1,"b":2})),
        });
    let mut second = first.clone();
    second.settings_config =
        serde_json::from_str(r#"{"model":"m1","env":{"nested":{"b":2,"a":1},"base":"fixture"}}"#)
            .unwrap();
    second.meta.as_mut().unwrap().local_proxy_request_overrides =
        Some(crate::provider::LocalProxyRequestOverrides {
            headers: std::collections::HashMap::from([
                ("X-C".into(), "3".into()),
                ("X-B".into(), "2".into()),
                ("X-A".into(), "1".into()),
            ]),
            body: Some(serde_json::from_str(r#"{"b":2,"a":1}"#).unwrap()),
        });
    let ladder = policy();
    let body = json!({});
    assert_eq!(
        latency_route_key(&first, &ladder, "claude", "m1", &body, true, "/v1/messages"),
        latency_route_key(
            &second,
            &ladder,
            "claude",
            "m1",
            &body,
            true,
            "/v1/messages"
        ),
    );
}

struct DropCounter(Arc<AtomicUsize>);
impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn latency_deadline_times_out_pending_and_drops_attempt() {
    let dropped = Arc::new(AtomicUsize::new(0));
    let guard = DropCounter(dropped.clone());
    let (sender, receiver) = tokio::sync::oneshot::channel();
    sender.send(Duration::from_millis(10)).unwrap();
    let attempt = async move {
        let _guard = guard;
        futures::future::pending::<Result<(), ProxyError>>().await
    };
    assert!(matches!(
        with_latency_deadline(attempt, receiver).await,
        Err(ProxyError::Timeout(_))
    ));
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn latency_deadline_disabled_sender_keeps_attempt_alive_until_completion() {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    drop(sender);
    let attempt = async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(42)
    };
    assert_eq!(with_latency_deadline(attempt, receiver).await.unwrap(), 42);
}

#[tokio::test]
async fn latency_deadline_completed_attempt_drops_unsent_sender_and_guard() {
    let dropped = Arc::new(AtomicUsize::new(0));
    let guard = DropCounter(dropped.clone());
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let attempt = async move {
        let _guard = guard;
        let _sender = sender;
        Ok(7)
    };
    assert_eq!(with_latency_deadline(attempt, receiver).await.unwrap(), 7);
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
}

async fn assert_http_latency_recovery(app_type: AppType, streaming: bool, slow_success: bool) {
    assert!(
        !slow_success || streaming,
        "soft latency test uses the default streaming threshold"
    );
    use std::sync::atomic::{AtomicBool, AtomicU64};
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let primary_fast = Arc::new(AtomicBool::new(false));
    let attempts = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let reject_all = Arc::new(AtomicBool::new(false));
    let reject = reject_all.clone();
    let upstream_fast = primary_fast.clone();
    let observed = attempts.clone();
    let endpoint = if matches!(app_type, AppType::Codex | AppType::Hermes) {
        "/v1/responses"
    } else {
        "/v1/messages"
    };
    let app = Router::new().route(
        endpoint,
        post(move |Json(body): Json<Value>| {
            let fast = upstream_fast.clone();
            let reject = reject.clone();
            let observed = observed.clone();
            async move {
                let model = body["model"].as_str().unwrap().to_string();
                observed.lock().unwrap().push(model.clone());
                if reject.load(Ordering::SeqCst) {
                    return http::Response::builder().status(404).body(Body::from(
                        r#"{"error":{"code":"model_not_found","message":"fixture-secret-upstream-error"}}"#
                    )).unwrap();
                }
                if model == "m1" && !fast.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_secs(if slow_success { 9 } else { 2 })).await;
                }
                let value = if body.get("input").is_some() {
                    json!({"id":"resp_fixture","object":"response","status":"completed","model":model,
                        "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":format!("OK:{model}")}]}],
                        "usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}})
                } else {
                    json!({"id":"msg_fixture","type":"message","role":"assistant","model":model,
                "content":[{"type":"text","text":format!("OK:{model}")}],
                "stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}})
                };
                let content_type = if streaming { "text/event-stream" } else { "application/json" };
                let payload = if streaming && body.get("input").is_some() {
                    format!("event: response.completed\ndata: {}\n\n", json!({"type":"response.completed","response":value}))
                } else if streaming {
                    let start = json!({"type":"message_start","message":{
                        "id":"msg_fixture","type":"message","role":"assistant","model":model,
                        "content":[],"stop_reason":null,"stop_sequence":null,
                        "usage":{"input_tokens":1,"output_tokens":0}}});
                    let block = json!({"type":"content_block_start","index":0,
                        "content_block":{"type":"text","text":""}});
                    let delta = json!({"type":"content_block_delta","index":0,
                        "delta":{"type":"text_delta","text":format!("OK:{model}")}});
                    let stop = json!({"type":"content_block_stop","index":0});
                    let end = json!({"type":"message_delta","delta":{
                        "stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":1}});
                    format!("event: message_start\ndata: {start}\n\nevent: content_block_start\ndata: {block}\n\nevent: content_block_delta\ndata: {delta}\n\nevent: content_block_stop\ndata: {stop}\n\nevent: message_delta\ndata: {end}\n\nevent: message_stop\ndata: {{\"type\":\"message_stop\"}}\n\n")
                } else { serde_json::to_string(&value).unwrap() };
                http::Response::builder().header("content-type", content_type).body(Body::from(payload)).unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let tick = Arc::new(AtomicU64::new(0));
    let clock_tick = tick.clone();
    let start = std::time::Instant::now();
    let registry =
        super::super::model_latency::ModelLatencyRegistry::with_clock(Arc::new(move || {
            start + Duration::from_secs(clock_tick.load(Ordering::SeqCst))
        }));
    let timeout = Duration::from_secs(if slow_success { 20 } else { 1 });
    let mut forwarder = test_forwarder(timeout, timeout);
    Arc::get_mut(&mut forwarder.router).unwrap().model_latency = Arc::new(registry);
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    forwarder.current_provider_id_at_start = "fixture".into();
    let mut provider = provider();
    provider.settings_config = json!({"env":{"ANTHROPIC_BASE_URL":base,
        "ANTHROPIC_AUTH_TOKEN":"fixture-only","ANTHROPIC_MODEL":"m1"}});
    let db = forwarder.router.database();
    if matches!(app_type, AppType::Codex | AppType::Hermes) {
        provider.settings_config =
            json!({"base_url":base,"model":"m1","auth":{"OPENAI_API_KEY":"fixture-only"}});
    } else if app_type == AppType::ClaudeDesktop {
        provider
            .meta
            .as_mut()
            .unwrap()
            .claude_desktop_model_routes
            .insert(
                "claude-sonnet-4-6".into(),
                crate::provider::ClaudeDesktopModelRoute {
                    model: "m1".into(),
                    label_override: None,
                    supports_1m: Some(false),
                },
            );
    }
    db.save_provider(app_type.as_str(), &provider).unwrap();
    db.set_current_provider(app_type.as_str(), &provider.id)
        .unwrap();
    let observation_connection = uuid::Uuid::new_v4().to_string();
    provider.settings_config["ccSwitchWorkspace"] = json!({
        "connectionId": observation_connection, "revision": 1, "modelId": "m1"
    });
    for (index, (at, fast, enabled, expected, expected_attempts)) in [
        (
            0,
            false,
            true,
            if slow_success { "m1" } else { "m2" },
            if slow_success {
                vec!["m1"]
            } else {
                vec!["m1", "m2"]
            },
        ),
        (
            0,
            false,
            true,
            if slow_success { "m1" } else { "m2" },
            if slow_success { vec!["m1"] } else { vec!["m2"] },
        ),
        (0, true, true, "m2", vec!["m2"]),
        (0, true, false, "m1", vec!["m1"]),
        (0, true, true, "m2", vec!["m2"]),
        (31, true, true, "m1", vec!["m1"]),
        (31, true, true, "m2", vec!["m2"]),
        (62, true, true, "m1", vec!["m1"]),
        (62, true, true, "m1", vec!["m1"]),
    ]
    .into_iter()
    .enumerate()
    {
        tick.store(at, Ordering::SeqCst);
        primary_fast.store(fast, Ordering::SeqCst);
        attempts.lock().unwrap().clear();
        forwarder.model_fallback_ladder.enabled = enabled;
        let request = match app_type {
            AppType::Codex => json!({"model":"m1","stream":streaming,"input":"hello"}),
            AppType::ClaudeDesktop => {
                json!({"model":"claude-sonnet-4-6","stream":streaming,"messages":[{"role":"user","content":"hello"}]})
            }
            _ => {
                json!({"model":"m1","stream":streaming,"messages":[{"role":"user","content":"hello"}]})
            }
        };
        let result = forwarder
            .forward_with_retry(
                &app_type,
                http::Method::POST,
                endpoint,
                request,
                HeaderMap::new(),
                Extensions::new(),
                vec![provider.clone()],
            )
            .await
            .unwrap_or_else(|failure| {
                panic!(
                    "app={app_type:?}, streaming={streaming}, slow_success={slow_success}, at={at}: {}",
                    failure.error
                )
            });
        assert_eq!(result.outbound_model.as_deref(), Some(expected));
        let observed = crate::proxy::model_observations::for_binding(
            app_type.as_str(),
            &provider.id,
            &observation_connection,
            1,
        )
        .unwrap();
        let events = serde_json::to_value(&observed.events).unwrap();
        let requests: Vec<_> = events
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "request")
            .collect();
        assert_eq!(requests.len(), index + 1);
        let latest = requests[0];
        assert_eq!(latest["responseModel"], expected);
        assert_eq!(latest["sent"], expected_attempts.len());
        assert_eq!(
            latest["result"],
            if expected == "m1" {
                "primary_response"
            } else {
                "fallback_response"
            }
        );
        if expected == "m2" {
            assert_eq!(
                latest["cause"],
                if expected_attempts.len() == 2 {
                    "timeout"
                } else {
                    "cooldown"
                }
            );
            assert_eq!(latest["skipped"], usize::from(expected_attempts.len() == 1));
        }
        if index == 5 || index == 7 {
            let latest_transition = events
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["type"] == "transition")
                .unwrap();
            assert_eq!(
                latest_transition["change"],
                if index == 5 {
                    "probe_progress"
                } else {
                    "priority_restored"
                }
            );
        }
        let observed = observed.records;
        assert_eq!(observed[0].to_model, expected);
        assert_eq!(
            observed[0].kind,
            if expected == "m1" {
                "primary"
            } else {
                "fallback"
            }
        );
        assert_eq!(observed[0].outcome, "response_started");
        // A request that times out on m1 records only the accepted m2 response.
        assert_eq!(
            observed[0].from_model.as_deref(),
            if expected == "m1" { None } else { Some("m1") }
        );
        let body = result
            .response
            .bytes_with_limit(MAX_RESPONSE_BODY_BYTES)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&body)
                .matches(&format!("OK:{expected}"))
                .count(),
            1,
            "the selected model must produce exactly one marked answer"
        );
        if !streaming {
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["model"], expected);
        }
        assert_eq!(
            *attempts.lock().unwrap(),
            expected_attempts,
            "at={at}, primary_fast={fast}"
        );
        assert_eq!(
            db.get_current_provider(app_type.as_str())
                .unwrap()
                .as_deref(),
            Some("fixture")
        );
        assert_eq!(
            db.get_model_route_health("fixture", app_type.as_str(), "m1")
                .await
                .unwrap()
                .consecutive_failures,
            0,
            "slowness and suppressed attempts must not mark primary unavailable"
        );
    }
    // Fail both real upstream calls after a successful recovery on this same binding.
    reject_all.store(true, Ordering::SeqCst);
    attempts.lock().unwrap().clear();
    let request = match app_type {
        AppType::Codex => json!({"model":"m1","stream":streaming,"input":"hello"}),
        AppType::ClaudeDesktop => {
            json!({"model":"claude-sonnet-4-6","stream":streaming,"messages":[]})
        }
        _ => json!({"model":"m1","stream":streaming,"messages":[]}),
    };
    let failure = forwarder
        .forward_with_retry(
            &app_type,
            http::Method::POST,
            endpoint,
            request,
            HeaderMap::new(),
            Extensions::new(),
            vec![provider.clone()],
        )
        .await
        .err()
        .unwrap();
    assert!(matches!(
        failure.error,
        ProxyError::UpstreamError { status: 404, .. }
    ));
    assert_eq!(*attempts.lock().unwrap(), ["m1", "m2"]);
    let observed = crate::proxy::model_observations::for_binding(
        app_type.as_str(),
        &provider.id,
        &observation_connection,
        1,
    )
    .unwrap();
    let latest = serde_json::to_value(&observed.events[0]).unwrap();
    assert_eq!(latest["result"], "no_response");
    assert_eq!(latest["sent"], 2);
    assert_eq!(latest["stop"], "exhausted");
    assert_eq!(latest["allCandidatesFailed"], true);
    assert!(!latest.to_string().contains("fixture-secret"));
    assert_eq!(observed.records[0].to_model, "m1");
    server.abort();
    let primary_health = db
        .get_model_route_health("fixture", app_type.as_str(), "m1")
        .await
        .unwrap();
    assert_eq!(
        primary_health.consecutive_failures, 1,
        "only the final model rejection counts against availability"
    );
}

#[tokio::test]
async fn latency_actual_http_requests_degrade_probe_and_restore_primary_priority() {
    assert_http_latency_recovery(AppType::Claude, false, false).await;
    assert_http_latency_recovery(AppType::Claude, true, false).await;
    assert_http_latency_recovery(AppType::Claude, true, true).await;
}

#[tokio::test]
async fn latency_codex_http_requests_degrade_probe_restore_and_disable() {
    assert_http_latency_recovery(AppType::Codex, false, false).await;
    assert_http_latency_recovery(AppType::Codex, true, false).await;
    assert_http_latency_recovery(AppType::Codex, true, true).await;
}

#[tokio::test]
async fn latency_desktop_http_requests_degrade_probe_restore_and_disable() {
    assert_http_latency_recovery(AppType::ClaudeDesktop, false, false).await;
    assert_http_latency_recovery(AppType::ClaudeDesktop, true, false).await;
    assert_http_latency_recovery(AppType::ClaudeDesktop, true, true).await;
}

#[tokio::test]
async fn latency_total_request_budget_does_not_suppress_a_healthy_model() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let received = Arc::new(AtomicUsize::new(0));
    let capture = received.clone();
    let app = Router::new().route(
        "/v1/messages",
        post(move |Json(body): Json<Value>| {
            capture.fetch_add(1, Ordering::SeqCst);
            assert_eq!(body["model"], "m1");
            async {
                tokio::time::sleep(Duration::from_millis(500)).await;
                Json(
                    json!({"id":"msg_fixture","type":"message","role":"assistant","model":"m1",
                "content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn",
                "usage":{"input_tokens":1,"output_tokens":1}}),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = provider();
    provider.settings_config =
        json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"}});
    let mut forwarder = test_forwarder(Duration::from_secs(2), Duration::from_secs(2));
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    let db = forwarder.router.database();
    db.save_provider("claude", &provider).unwrap();
    let mut permit = None;
    let body = json!({"model":"m1","stream":false,"messages":[{"role":"user","content":"hello"}]});
    let adapter = get_adapter(&AppType::Claude).unwrap();
    let result = forwarder
        .forward(
            &AppType::Claude,
            &http::Method::POST,
            &provider,
            "/v1/messages",
            &body,
            &HeaderMap::new(),
            &Extensions::new(),
            adapter.as_ref(),
            None,
            &mut permit,
            Some(Duration::from_millis(100)),
        )
        .await;
    server.abort();
    assert_eq!(received.load(Ordering::SeqCst), 1);
    let failure = result
        .err()
        .expect("the internal total request budget must expire");
    assert!(matches!(failure.error, ProxyError::Timeout(_)));
    assert_eq!(failure.outbound_model.as_deref(), Some("m1"));
    let key = latency_route_key(
        &provider,
        &forwarder.model_fallback_ladder,
        "claude",
        "m1",
        &body,
        false,
        "/v1/messages",
    );
    let next = forwarder
        .router
        .model_latency
        .acquire(key, ModelLatencyPolicy::for_request(false, false))
        .expect("exhausting the overall request budget is not model slowness evidence");
    assert!(
        !next.is_probe(),
        "a neutral timeout must leave normal admission intact"
    );
    forwarder
        .record_model_failure(&provider, "claude", Some("m1"), &failure.error, &mut permit)
        .await;
    assert_eq!(
        db.get_model_route_health(&provider.id, "claude", "m1")
            .await
            .unwrap()
            .consecutive_failures,
        0
    );
}

#[tokio::test]
async fn latency_hermes_http_requests_degrade_probe_restore_and_disable() {
    assert_http_latency_recovery(AppType::Hermes, false, false).await;
    assert_http_latency_recovery(AppType::Hermes, true, false).await;
}
