use super::*;
use axum::{routing::post, Router};

async fn validate_fixture(
    protocol: Protocol,
    body: &'static str,
    streaming: bool,
    minimum_budget: u64,
) -> ValidationResult {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().fallback(post(
                move |axum::Json(request): axum::Json<Value>| async move {
                    let budget = request
                        .get("max_tokens")
                        .or_else(|| request.get("max_output_tokens"))
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    if budget < minimum_budget {
                        return (
                            axum::http::StatusCode::BAD_REQUEST,
                            [("content-type", "application/json")],
                            "{\"error\":{\"message\":\"insufficient output budget\"}}",
                        );
                    }
                    (
                        axum::http::StatusCode::OK,
                        [(
                            "content-type",
                            if streaming {
                                "text/event-stream"
                            } else {
                                "application/json"
                            },
                        )],
                        body,
                    )
                },
            )),
        )
        .await
        .unwrap();
    });
    let connection = ConnectionRevision {
        revision: 1,
        base_url: format!("http://{address}/v1"),
        api_key: "fixture-key".into(),
        protocol,
    };
    let (valid, code, message) = probe(&connection, "reasoning-model", None).await;
    server.abort();
    ValidationResult {
        app_id: "codex".into(),
        model_id: "reasoning-model".into(),
        revision: 1,
        valid,
        code,
        message,
        checked_at: String::new(),
    }
}

#[tokio::test]
async fn probe_accepts_completed_responses_after_reasoning_output() {
    let result = validate_fixture(Protocol::Responses, "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[{\"type\":\"reasoning\",\"summary\":[]},{\"type\":\"message\",\"content\":[{\"type\":\"output_text\",\"text\":\"OK\"}]}]}}\n\n", true, 0).await;
    assert!(result.valid, "{result:?}");
}

#[tokio::test]
async fn probe_accepts_text_after_anthropic_thinking_block() {
    let result = validate_fixture(Protocol::Messages, "{\"content\":[{\"type\":\"thinking\",\"thinking\":\"checking\"},{\"type\":\"text\",\"text\":\"OK\"}],\"stop_reason\":\"end_turn\"}", false, 0).await;
    assert!(result.valid, "{result:?}");
}

#[tokio::test]
async fn probe_rejects_text_followed_by_stream_error() {
    let result = validate_fixture(Protocol::Responses, "data: {\"type\":\"response.output_text.delta\",\"delta\":\"OK\"}\n\ndata: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"message\":\"fixture-key must not leak\"}}}\n\n", true, 0).await;
    assert!(
        !result.valid,
        "a partial answer followed by an error is not successful validation"
    );
    assert_eq!(result.code, "MODEL_RESPONSE_ERROR");
    assert!(!result.message.contains("fixture-key"));
}

#[tokio::test]
async fn probe_rejects_unterminated_sse_even_after_text() {
    let result = validate_fixture(
        Protocol::Chat,
        "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"}}]}\n\n",
        true,
        0,
    )
    .await;
    assert!(!result.valid);
    assert_eq!(result.code, "STREAM_INCOMPLETE");
}
#[tokio::test]
async fn http_200_without_model_content_is_not_validation_success() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/v1/chat/completions",
                post(|| async { axum::Json(json!({"ok":true})) }),
            ),
        )
        .await
        .unwrap();
    });
    let db = Database::memory().unwrap();
    let c = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "test".into(),
            base_url: format!("http://{address}/v1"),
            api_key: Some("fake-key".into()),
            protocol: Protocol::Chat,
        },
        None,
    )
    .unwrap();
    let result = validate_selections(
        &db,
        &c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "m".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    server.abort();
    assert!(
        !result[0].valid,
        "HTTP-only success is not evidence of model functionality"
    );
}

#[tokio::test]
async fn probe_allocates_budget_for_reasoning_before_answer() {
    let result = validate_fixture(
        Protocol::Responses,
        "{\"status\":\"completed\",\"output\":[{\"content\":[{\"text\":\"OK\"}]}]}",
        false,
        1024,
    )
    .await;
    assert!(result.valid, "{result:?}");
}

#[tokio::test]
async fn probe_retries_explicit_chat_token_parameter_incompatibility_once() {
    use std::sync::{Arc, Mutex};
    let observed = Arc::new(Mutex::new(Vec::<Value>::new()));
    let capture = observed.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new().fallback(post(move |axum::Json(body): axum::Json<Value>| {
        let capture = capture.clone();
        async move {
            capture.lock().unwrap().push(body.clone());
            if body.get("max_tokens").is_some() {
                (axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({"error":{"code":"unsupported_parameter","param":"max_tokens","message":"max_tokens is not supported; use max_completion_tokens"}})))
            } else {
                (axum::http::StatusCode::OK, axum::Json(json!({"choices":[{"message":{"content":"OK"},"finish_reason":"stop"}]})))
            }
        }
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let c = ConnectionRevision {
        revision: 1,
        base_url: format!("http://{address}/v1"),
        api_key: "fixture-key".into(),
        protocol: Protocol::Chat,
    };
    let result = probe(&c, "reasoning-model", None).await;
    server.abort();
    assert!(result.0, "{result:?}");
    let bodies = observed.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0]["max_tokens"], 1024);
    assert!(bodies[1].get("max_tokens").is_none());
    assert_eq!(bodies[1]["max_completion_tokens"], 1024);
}

#[tokio::test]
async fn probe_does_not_retry_other_chat_errors() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    for status in [400u16, 401, 403] {
        let calls = Arc::new(AtomicUsize::new(0));
        let capture = calls.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new().fallback(post(move || {
            let capture = capture.clone();
            async move {
                capture.fetch_add(1, Ordering::SeqCst);
                (axum::http::StatusCode::from_u16(status).unwrap(), axum::Json(json!({"error":{"code":"unsupported_parameter","param":"other","message":"fixture-key secret"}})))
            }
        }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let c = ConnectionRevision {
            revision: 1,
            base_url: format!("http://{address}/v1"),
            api_key: "fixture-key".into(),
            protocol: Protocol::Chat,
        };
        let result = probe(&c, "model", None).await;
        server.abort();
        assert!(!result.0);
        assert!(!result.2.contains("fixture-key"));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "{status}");
    }
}

#[tokio::test]
async fn probe_does_not_retry_reverse_token_parameter_error() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let capture = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new().fallback(post(move || {
        let capture = capture.clone();
        async move {
            capture.fetch_add(1, Ordering::SeqCst);
            (http::StatusCode::BAD_REQUEST, axum::Json(json!({"error":{"code":"unsupported_parameter","param":"max_completion_tokens","message":"max_completion_tokens is not supported; use max_tokens"}})))
        }
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let c = ConnectionRevision {
        revision: 1,
        base_url: format!("http://{address}/v1"),
        api_key: "fixture-key".into(),
        protocol: Protocol::Chat,
    };
    let result = probe(&c, "model", None).await;
    server.abort();
    assert!(!result.0);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "explicit reverse parameter must not trigger compensation"
    );
}

#[tokio::test]
async fn probe_rejects_anthropic_nested_output_exhaustion_after_text() {
    let result = validate_fixture(Protocol::Messages, "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"OK\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n", true, 0).await;
    assert!(!result.valid);
    assert_eq!(result.code, "OUTPUT_LIMIT_REACHED");
}

#[tokio::test]
async fn probe_rejects_content_filtered_chat_even_with_partial_text() {
    let result = validate_fixture(Protocol::Chat, "{\"choices\":[{\"message\":{\"content\":\"partial\"},\"finish_reason\":\"content_filter\"}]}", false, 0).await;
    assert!(!result.valid);
    assert_eq!(result.code, "MODEL_RESPONSE_ERROR");
}

#[tokio::test]
async fn probe_reports_transport_interruption_instead_of_protocol_error() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new().fallback(post(|| async {
        let stream = async_stream::stream! {
            yield Ok::<_, std::io::Error>(bytes::Bytes::from_static(b": keepalive\n\n"));
            tokio::time::sleep(Duration::from_millis(20)).await;
            yield Err(std::io::Error::other("fixture-key secret"));
        };
        axum::http::Response::builder()
            .header("content-type", "text/event-stream")
            .body(axum::body::Body::from_stream(stream))
            .unwrap()
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let c = ConnectionRevision {
        revision: 1,
        base_url: format!("http://{address}/v1"),
        api_key: "fixture-key".into(),
        protocol: Protocol::Responses,
    };
    let result = probe(&c, "model", None).await;
    server.abort();
    assert_eq!(result.1, "STREAM_INTERRUPTED");
    assert!(!result.2.contains("fixture-key"));
}

#[tokio::test]
async fn probe_accepts_complete_json_when_gateway_keeps_stream_content_type() {
    let result = validate_fixture(
        Protocol::Responses,
        "{\"status\":\"completed\",\"output\":[{\"content\":[{\"text\":\"OK\"}]}]}",
        true,
        0,
    )
    .await;
    assert!(result.valid, "{result:?}");
}

#[tokio::test]
async fn probe_rejects_explicitly_unfinished_json_with_partial_text() {
    for (protocol, body) in [
        (
            Protocol::Responses,
            "{\"status\":\"in_progress\",\"output_text\":\"partial\"}",
        ),
        (
            Protocol::Responses,
            "{\"status\":\"queued\",\"output_text\":\"partial\"}",
        ),
        (
            Protocol::Chat,
            "{\"choices\":[{\"message\":{\"content\":\"partial\"},\"finish_reason\":null}]}",
        ),
        (
            Protocol::Messages,
            "{\"content\":[{\"type\":\"text\",\"text\":\"partial\"}],\"stop_reason\":null}",
        ),
    ] {
        let result = validate_fixture(protocol, body, false, 0).await;
        assert!(
            !result.valid,
            "explicitly unfinished response must fail: {result:?}"
        );
        assert_eq!(result.code, "MODEL_RESPONSE_ERROR");
    }
}

#[tokio::test]
async fn probe_requires_protocol_specific_stream_completion() {
    for (protocol, body) in [
        (Protocol::Responses, "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\ndata: [DONE]\n\n"),
        (Protocol::Messages, "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"partial\"}}\n\ndata: [DONE]\n\n"),
    ] {
        let result = validate_fixture(protocol, body, true, 0).await;
        assert!(!result.valid, "Chat sentinel must not complete other protocols: {result:?}");
        assert_eq!(result.code, "STREAM_INCOMPLETE");
    }
}

async fn stability_fixture(
    respond: impl Fn(usize, &Value) -> (http::StatusCode, Value) + Send + Sync + 'static,
) -> (
    ConnectionRevision,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let capture = calls.clone();
    let respond = Arc::new(respond);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new().fallback(post(move |axum::Json(body): axum::Json<Value>| {
        let index = capture.fetch_add(1, Ordering::SeqCst);
        let (status, value) = respond(index, &body);
        async move { (status, axum::Json(value)) }
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (
        ConnectionRevision {
            revision: 1,
            base_url: format!("http://{address}/v1"),
            api_key: "fixture-key".into(),
            protocol: Protocol::Responses,
        },
        calls,
        server,
    )
}

#[tokio::test]
async fn validation_stability_retries_transient_status_once() {
    use std::sync::atomic::Ordering;
    for status in [429, 500, 502, 503, 504] {
        let (c, calls, server) = stability_fixture(move |index, _| {
            if index == 0 {
                (
                    http::StatusCode::from_u16(status).unwrap(),
                    json!({"error":{"message":"temporary"}}),
                )
            } else {
                (
                    http::StatusCode::OK,
                    json!({"status":"completed","output_text":"OK"}),
                )
            }
        })
        .await;
        let result = probe(&c, "model", None).await;
        server.abort();
        assert!(result.0, "status={status}: {result:?}");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}

#[tokio::test]
async fn validation_stability_stops_after_second_transient_error() {
    use std::sync::atomic::Ordering;
    let (c, calls, server) =
        stability_fixture(|_, _| (http::StatusCode::TOO_MANY_REQUESTS, json!({"error":{}}))).await;
    let result = probe(&c, "model", None).await;
    server.abort();
    assert_eq!(result.1, "RATE_LIMITED");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn validation_stability_increases_exhausted_output_budget_once() {
    use std::sync::atomic::Ordering;
    let (c, calls, server) = stability_fixture(|index, body| {
        assert_eq!(
            body["max_output_tokens"],
            if index == 0 { 1024 } else { 4096 }
        );
        if index == 0 {
            (
                http::StatusCode::OK,
                json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}),
            )
        } else {
            (
                http::StatusCode::OK,
                json!({"status":"completed","output_text":"OK"}),
            )
        }
    })
    .await;
    let result = probe(&c, "model", None).await;
    server.abort();
    assert!(result.0, "{result:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn validation_stability_stops_after_second_output_exhaustion() {
    use std::sync::atomic::Ordering;
    let (c, calls, server) = stability_fixture(|_, _| {
        (
            http::StatusCode::OK,
            json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}),
        )
    })
    .await;
    let result = probe(&c, "model", None).await;
    server.abort();
    assert_eq!(result.1, "OUTPUT_LIMIT_REACHED");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn validation_stability_reuses_one_model_probe_across_clients() {
    use std::sync::atomic::Ordering;
    let (c, calls, server) = stability_fixture(|_, _| {
        (
            http::StatusCode::OK,
            json!({"status":"completed","output_text":"OK"}),
        )
    })
    .await;
    let db = Database::memory().unwrap();
    let connection = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "shared".into(),
            base_url: c.base_url,
            api_key: Some(c.api_key),
            protocol: c.protocol,
        },
        None,
    )
    .unwrap();
    let selections: Vec<_> = ["codex", "claude", "claude-desktop"]
        .into_iter()
        .map(|app| Selection {
            app_id: app.into(),
            model_id: "same-model".into(),
            model_fallback_policy: None,
        })
        .collect();
    let results = validate_selections(&db, &connection.id, 1, selections.clone())
        .await
        .unwrap();
    server.abort();
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|result| result.valid));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    for selection in &selections {
        assert!(validation_cache::recently_validated(&db, &connection.id, 1, selection).unwrap());
    }
}

#[tokio::test]
async fn validation_stability_preserves_effort_and_reasoning_budget_on_retry() {
    for protocol in [Protocol::Responses, Protocol::Chat] {
        let expected_protocol = protocol.clone();
        let (mut c, _, server) = stability_fixture(move |index, body| {
            let (effort, budget) = if matches!(expected_protocol, Protocol::Chat) {
                (&body["reasoning_effort"], &body["max_tokens"])
            } else {
                (&body["reasoning"]["effort"], &body["max_output_tokens"])
            };
            assert_eq!(effort, "high");
            assert_eq!(
                budget, 4096,
                "effort probes must exercise thinking on the first request"
            );
            if index == 0 {
                (http::StatusCode::SERVICE_UNAVAILABLE, json!({"error":{}}))
            } else if matches!(expected_protocol, Protocol::Chat) {
                (
                    http::StatusCode::OK,
                    json!({"choices":[{"message":{"content":"OK"},"finish_reason":"stop"}]}),
                )
            } else {
                (
                    http::StatusCode::OK,
                    json!({"status":"completed","output_text":"OK"}),
                )
            }
        })
        .await;
        c.protocol = protocol;
        let result = probe_impl::probe_connection_with_effort(&c, "model", "high").await;
        server.abort();
        assert!(result.0, "{result:?}");
    }
}

#[tokio::test]
async fn validation_stability_keeps_distinct_model_results_separate() {
    use std::sync::atomic::Ordering;
    let (c, calls, server) = stability_fixture(|_, body| {
        if body["model"] == "denied-model" {
            (http::StatusCode::UNAUTHORIZED, json!({"error":{}}))
        } else {
            (
                http::StatusCode::OK,
                json!({"status":"completed","output_text":"OK"}),
            )
        }
    })
    .await;
    let db = Database::memory().unwrap();
    let connection = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "separate".into(),
            base_url: c.base_url,
            api_key: Some(c.api_key),
            protocol: c.protocol,
        },
        None,
    )
    .unwrap();
    let selections: Vec<_> = [
        ("codex", "denied-model"),
        ("claude", "good-model"),
        ("claude-desktop", "denied-model"),
    ]
    .into_iter()
    .map(|(app, model)| Selection {
        app_id: app.into(),
        model_id: model.into(),
        model_fallback_policy: None,
    })
    .collect();
    let results = validate_selections(&db, &connection.id, 1, selections.clone())
        .await
        .unwrap();
    server.abort();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(!results[0].valid);
    assert!(results[1].valid);
    assert!(!results[2].valid);
    for (selection, result) in selections.iter().zip(results) {
        assert_eq!(
            validation_cache::recently_validated(&db, &connection.id, 1, selection).unwrap(),
            result.valid
        );
    }
}

#[tokio::test]
async fn validation_stability_token_compatibility_keeps_increased_budget() {
    use std::sync::atomic::Ordering;
    let (mut c, calls, server) = stability_fixture(|index, body| {
        match index {
            0 => {
                assert_eq!(body["max_tokens"], 1024);
                (http::StatusCode::OK, json!({"choices":[{"finish_reason":"length"}]}))
            }
            1 => {
                assert_eq!(body["max_tokens"], 4096);
                (http::StatusCode::BAD_REQUEST, json!({"error":{"code":"unsupported_parameter","param":"max_tokens","message":"max_tokens is not supported; use max_completion_tokens"}}))
            }
            _ => {
                assert!(body.get("max_tokens").is_none());
                assert_eq!(body["max_completion_tokens"], 4096);
                (http::StatusCode::OK, json!({"choices":[{"message":{"content":"OK"},"finish_reason":"stop"}]}))
            }
        }
    }).await;
    c.protocol = Protocol::Chat;
    let result = probe(&c, "model", None).await;
    server.abort();
    assert!(result.0, "{result:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn validation_stability_effort_budget_is_not_repeated_when_exhausted() {
    use std::sync::atomic::Ordering;
    let (c, calls, server) = stability_fixture(|_, _| {
        (
            http::StatusCode::OK,
            json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}),
        )
    })
    .await;
    let result = probe_impl::probe_connection_with_effort(&c, "model", "high").await;
    server.abort();
    assert_eq!(result.1, "OUTPUT_LIMIT_REACHED");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn validation_stability_honors_long_or_invalid_retry_after_without_retry() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    for retry_after in [
        "120".to_owned(),
        (Utc::now() + chrono::Duration::hours(1))
            .format("%a, %d %b %Y %H:%M:%S GMT")
            .to_string(),
        "invalid cooldown".to_owned(),
    ] {
        let calls = Arc::new(AtomicUsize::new(0));
        let capture = calls.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new().fallback(post(move || {
            capture.fetch_add(1, Ordering::SeqCst);
            let retry_after = retry_after.clone();
            async move {
                (
                    http::StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", retry_after)],
                    "temporary",
                )
            }
        }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let c = ConnectionRevision {
            revision: 1,
            base_url: format!("http://{address}/v1"),
            api_key: "fixture".into(),
            protocol: Protocol::Responses,
        };
        let started = std::time::Instant::now();
        let result = probe(&c, "model", None).await;
        server.abort();
        assert_eq!(result.1, "RATE_LIMITED");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "must not retry earlier than the server permits"
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
