//! Regressions for latency admission, route identity, local preparation and repair replay.
use super::latency_routing_tests::{policy, provider};
use super::tests::test_forwarder;
use super::*;
use axum::{routing::post, Json, Router};
use http::{HeaderMap, StatusCode};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[test]
fn latency_review_endpoint_operations_are_isolated_without_retaining_query_secrets() {
    let provider = provider();
    let ladder = policy();
    let body = json!({"model":"m1"});
    let key =
        |endpoint| latency_route_key(&provider, &ladder, "codex", "m1", &body, false, endpoint);
    assert_ne!(key("/v1/responses"), key("/v1/responses/compact"));
    assert_eq!(key("/v1/responses"), key("/responses?token=fixture-only"));
    assert_eq!(key("/v1/responses"), key("/v1/v1/responses/"));
    assert!(!key("/responses?token=fixture-only").contains("fixture-only"));
}

#[tokio::test(start_paused = true)]
async fn latency_review_replay_keeps_remaining_wire_deadline_and_cancel_releases_probe() {
    use std::sync::atomic::AtomicU64;
    let tick = Arc::new(AtomicU64::new(0));
    let clock_tick = tick.clone();
    let clock_start = std::time::Instant::now();
    let registry =
        super::super::model_latency::ModelLatencyRegistry::with_clock(Arc::new(move || {
            clock_start + Duration::from_secs(clock_tick.load(Ordering::SeqCst))
        }));
    let policy = ModelLatencyPolicy::for_request(true, false);
    registry
        .acquire("route".into(), policy)
        .unwrap()
        .complete(ModelLatencyOutcome::Timeout);
    tick.store(31, Ordering::SeqCst);
    let permit = registry.acquire("route".into(), policy).unwrap();
    assert!(permit.is_probe());
    let mut context = RouteAttemptContext::new();
    context.latency = Some(LatencyAttempt {
        permit,
        identity: "route".into(),
        started: None,
        hard_limit: policy.hard_limit,
    });
    let (tx, rx) = tokio::sync::oneshot::channel();
    context.latency.as_mut().unwrap().begin_wire(&mut Some(tx));
    assert_eq!(rx.await.unwrap(), Duration::from_secs(20));
    tokio::time::advance(Duration::from_secs(15)).await;
    let (tx, rx) = tokio::sync::oneshot::channel();
    context.latency.as_mut().unwrap().begin_wire(&mut Some(tx));
    assert_eq!(rx.await.unwrap(), Duration::from_secs(5));
    assert!(
        registry.acquire("route".into(), policy).is_err(),
        "replay keeps its original single-probe lease"
    );
    drop(context);
    assert!(
        registry.acquire("route".into(), policy).is_err(),
        "cancellation releases neutrally with cooldown"
    );
    tick.store(62, Ordering::SeqCst);
    assert!(registry.acquire("route".into(), policy).unwrap().is_probe());
}

#[tokio::test]
async fn latency_review_unmatched_chain_keeps_an_unlimited_request_alive() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let received = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (observed, proceed) = (received.clone(), release.clone());
    let app = Router::new().route("/v1/messages", post(move |Json(body): Json<Value>| {
        let (observed, proceed) = (observed.clone(), proceed.clone());
        async move {
            assert_eq!(body["model"], "unrelated");
            observed.notify_one();
            proceed.notified().await;
            Json(json!({"id":"msg_fixture","type":"message","role":"assistant","model":"unrelated",
                "content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = provider();
    provider.settings_config =
        json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"}});
    let mut forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    forwarder.route_attempt_limits.max_total_attempts = 1;
    let task = tokio::spawn(async move {
        forwarder
            .forward_with_retry(
                &AppType::Claude,
                http::Method::POST,
                "/v1/messages",
                json!({"model":"unrelated","stream":true,"messages":[]}),
                HeaderMap::new(),
                Extensions::new(),
                vec![provider],
            )
            .await
    });
    received.notified().await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert!(
        !task.is_finished(),
        "an unrelated chain must not introduce a 60s request deadline"
    );
    tokio::time::resume();
    release.notify_one();
    assert!(task.await.unwrap().is_ok());
    server.abort();
}

async fn assert_pre_wire_preparation_is_not_model_latency(explicit_budget: bool) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let app = Router::new().route("/v1/messages", post(|| async {
        Json(json!({"id":"msg_fixture","type":"message","role":"assistant","model":"m1",
            "content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = provider();
    provider.settings_config =
        json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"}});
    let body = json!({"model":"m1","stream":true,"messages":[]});
    let mut forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    let registry = forwarder.router.model_latency.clone();
    let key = latency_route_key(
        &provider,
        &forwarder.model_fallback_ladder,
        "claude",
        "m1",
        &body,
        true,
        "/v1/messages",
    );
    let barrier = Arc::new(PreparationBarrier::default());
    forwarder.pre_auth_barrier = Some(barrier.clone());
    let task = tokio::spawn(async move {
        let adapter = get_adapter(&AppType::Claude).unwrap();
        forwarder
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
                &mut None,
                explicit_budget.then_some(Duration::from_secs(1)),
            )
            .await
    });
    barrier.entered.notified().await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(21)).await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    if explicit_budget {
        let failure = task
            .await
            .unwrap()
            .err()
            .expect("explicit total budget still bounds preparation");
        assert!(matches!(failure.error, ProxyError::Timeout(_)));
    } else {
        assert!(
            !task.is_finished(),
            "the model's wire deadline must not run during local preparation"
        );
        tokio::time::resume();
        barrier.release.notify_one();
        assert!(task.await.unwrap().is_ok());
    }
    let permit = registry
        .acquire(key, ModelLatencyPolicy::for_request(true, false))
        .expect("pre-wire waiting and cancellation must not suppress a model");
    assert!(!permit.is_probe());
    server.abort();
}

#[tokio::test]
async fn latency_review_auth_preparation_does_not_start_the_wire_deadline() {
    assert_pre_wire_preparation_is_not_model_latency(false).await;
}

#[tokio::test]
async fn latency_review_auth_explicit_budget_is_neutral_model_evidence() {
    assert_pre_wire_preparation_is_not_model_latency(true).await;
}

async fn assert_nonzero_timeout_eligibility(streaming: bool) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    for (model, enabled, joins, failover, should_timeout) in [
        ("unrelated", true, true, false, false),
        ("m1", false, true, false, false),
        ("m1", true, false, false, false),
        ("m1", true, true, false, true),
        ("unrelated", false, false, true, true),
    ] {
        let received = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let (observed, proceed) = (received.clone(), release.clone());
        let app = Router::new().route("/v1/messages", post(move || {
            let (observed, proceed) = (observed.clone(), proceed.clone());
            async move {
                observed.notify_one();
                proceed.notified().await;
                Json(json!({"id":"msg_fixture","type":"message","role":"assistant",
                    "content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut provider = provider();
        provider.meta.as_mut().unwrap().model_fallback_enabled = Some(joins);
        provider.settings_config =
            json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"}});
        let mut forwarder = test_forwarder(Duration::from_secs(5), Duration::from_secs(5));
        forwarder.model_fallback_ladder = policy();
        forwarder.model_fallback_ladder.enabled = enabled;
        forwarder.timeout_triggers_model_fallback = true;
        forwarder.auto_failover_enabled = failover;
        let body = json!({"model":model,"stream":streaming,"messages":[]});
        let task = tokio::spawn(async move {
            let adapter = get_adapter(&AppType::Claude).unwrap();
            forwarder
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
                    &mut None,
                    None,
                )
                .await
        });
        received.notified().await;
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(6)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(task.is_finished(), should_timeout,
            "model={model} enabled={enabled} joins={joins} failover={failover} streaming={streaming}");
        tokio::time::resume();
        release.notify_one();
        let result = task.await.unwrap();
        assert_eq!(result.is_err(), should_timeout);
        server.abort();
    }
}

#[tokio::test]
async fn latency_review_nonzero_nonstream_timeout_requires_an_eligible_outbound_chain() {
    assert_nonzero_timeout_eligibility(false).await;
}

#[tokio::test]
async fn latency_review_nonzero_stream_timeout_requires_an_eligible_outbound_chain() {
    assert_nonzero_timeout_eligibility(true).await;
}

#[tokio::test]
async fn latency_review_replay_preparation_keeps_the_existing_wire_deadline() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let app = Router::new().route(
        "/v1/messages",
        post(|| async {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":{"message":"fixture repair needed"}})),
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = provider();
    provider.settings_config =
        json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"}});
    let mut forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    let body = json!({"model":"m1","stream":true,"messages":[]});
    let mut context = RouteAttemptContext::new();
    let adapter = get_adapter(&AppType::Claude).unwrap();
    let mut permit = None;
    assert!(forwarder
        .forward_in_route(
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
            &mut context,
            None
        )
        .await
        .is_err());
    let barrier = Arc::new(PreparationBarrier::default());
    forwarder.pre_auth_barrier = Some(barrier.clone());
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(15)).await;
    let task = tokio::spawn(async move {
        forwarder
            .forward_in_route(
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
                &mut context,
                None,
            )
            .await
    });
    barrier.entered.notified().await;
    tokio::time::advance(Duration::from_secs(6)).await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    let expired = task.is_finished();
    if !expired {
        task.abort();
    }
    server.abort();
    assert!(
        expired,
        "preparation on replay must not escape the original remaining hard deadline"
    );
    assert!(matches!(
        task.await.unwrap().err().unwrap().error,
        ProxyError::Timeout(_)
    ));
}

#[tokio::test]
async fn latency_review_recovery_probe_can_rectify_and_restore_primary() {
    use std::sync::atomic::AtomicU64;
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let observed = seen.clone();
    let reject_repair = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reject = reject_repair.clone();
    let app = Router::new().route("/v1/messages", post(move |Json(body): Json<Value>| {
        observed.lock().unwrap().push(body["model"].as_str().unwrap().to_string());
        let reject = reject.clone();
        async move {
            let thinking = body["messages"][0]["content"].as_array().unwrap()
                .iter().any(|block| block["type"] == "thinking");
            if thinking || reject.load(Ordering::SeqCst) {
                return (StatusCode::BAD_REQUEST, Json(json!({"error":{"type":"invalid_request_error",
                    "message":"Invalid signature in thinking block"}})));
            }
            (StatusCode::OK, Json(json!({"id":"msg_fixture","type":"message","role":"assistant","model":body["model"],
                "content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}})))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = provider();
    provider.settings_config =
        json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"}});
    let connection = uuid::Uuid::new_v4().to_string();
    provider.settings_config["ccSwitchWorkspace"] = json!({"connectionId":connection,"revision":1,"modelId":"m1","modelFallbackPolicy":policy()});
    let events = || {
        crate::proxy::model_observations::for_binding("claude", &provider.id, &connection, 1)
            .unwrap()
            .events
            .into_iter()
            .map(|e| serde_json::to_value(e).unwrap())
            .filter(|e| e["type"] == "request")
            .collect::<Vec<_>>()
    };
    let body = json!({"model":"m1","stream":false,"messages":[{"role":"assistant","content":[
        {"type":"thinking","thinking":"fixture","signature":"fixture-only"},{"type":"text","text":"hello"}]}]});
    let tick = Arc::new(AtomicU64::new(0));
    let clock_tick = tick.clone();
    let start = std::time::Instant::now();
    let registry =
        super::super::model_latency::ModelLatencyRegistry::with_clock(Arc::new(move || {
            start + Duration::from_secs(clock_tick.load(Ordering::SeqCst))
        }));
    let mut forwarder = test_forwarder(Duration::from_secs(2), Duration::from_secs(2));
    forwarder.model_fallback_ladder = policy();
    forwarder.timeout_triggers_model_fallback = true;
    forwarder
        .router
        .database()
        .save_provider("claude", &provider)
        .unwrap();
    let key = latency_route_key(
        &provider,
        &forwarder.model_fallback_ladder,
        "claude",
        "m1",
        &body,
        false,
        "/v1/messages",
    );
    registry
        .acquire(key.clone(), ModelLatencyPolicy::for_request(false, false))
        .unwrap()
        .complete(ModelLatencyOutcome::Timeout);
    Arc::get_mut(&mut forwarder.router).unwrap().model_latency = Arc::new(registry.clone());
    for second in [31, 62] {
        tick.store(second, Ordering::SeqCst);
        seen.lock().unwrap().clear();
        let result = forwarder
            .forward_with_retry(
                &AppType::Claude,
                http::Method::POST,
                "/v1/messages",
                body.clone(),
                HeaderMap::new(),
                Extensions::new(),
                vec![provider.clone()],
            )
            .await
            .unwrap_or_else(|failure| panic!("recovery repair failed: {}", failure.error));
        assert_eq!(result.outbound_model.as_deref(), Some("m1"));
        assert_eq!(*seen.lock().unwrap(), vec!["m1", "m1"]);
        let observed = events();
        assert_eq!(observed.len(), if second == 31 { 1 } else { 2 });
        assert_eq!(observed[0]["sent"], 2);
        assert_eq!(observed[0]["result"], "primary_response");
        assert_eq!(observed[0]["steps"][0]["disposition"], "failed");
        assert_eq!(observed[0]["steps"][1]["disposition"], "response_started");
    }
    assert!(!registry
        .acquire(key, ModelLatencyPolicy::for_request(false, false))
        .unwrap()
        .is_probe());
    reject_repair.store(true, Ordering::SeqCst);
    seen.lock().unwrap().clear();
    assert!(forwarder
        .forward_with_retry(
            &AppType::Claude,
            http::Method::POST,
            "/v1/messages",
            body,
            HeaderMap::new(),
            Extensions::new(),
            vec![provider.clone()]
        )
        .await
        .is_err());
    assert_eq!(*seen.lock().unwrap(), vec!["m1", "m1"]);
    let observed = events();
    assert_eq!(observed.len(), 3);
    assert_eq!(observed[0]["result"], "no_response");
    assert_eq!(observed[0]["sent"], 2);
    assert_eq!(observed[0]["steps"][1]["disposition"], "failed");
    assert_eq!(observed[0]["allCandidatesFailed"], false);
    server.abort();
}
