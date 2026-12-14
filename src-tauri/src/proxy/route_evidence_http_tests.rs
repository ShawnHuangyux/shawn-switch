//! Compare actual upstream requests with the public reliability projection.
use super::latency_routing_tests::{policy, provider};
use super::tests::test_forwarder;
use super::*;
use axum::{routing::post, Json, Router};
use http::HeaderMap;
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;

struct HangingUpstream {
    forwarder: RequestForwarder,
    provider: Provider,
    connection: String,
    received: Arc<Mutex<Vec<String>>>,
    arrived: Arc<tokio::sync::Notify>,
    server: tokio::task::JoinHandle<()>,
}

impl HangingUpstream {
    async fn new(timeout: Duration) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        crate::proxy::http_client::init(None).unwrap();
        let received = Arc::new(Mutex::new(Vec::new()));
        let arrived = Arc::new(tokio::sync::Notify::new());
        let (capture, signal) = (received.clone(), arrived.clone());
        let app = Router::new().route(
            "/v1/messages",
            post(move |Json(body): Json<Value>| {
                capture
                    .lock()
                    .unwrap()
                    .push(body["model"].as_str().unwrap().to_owned());
                signal.notify_one();
                async { std::future::pending::<String>().await }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let connection = uuid::Uuid::new_v4().to_string();
        let mut provider = provider();
        provider.settings_config = json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"},
            "ccSwitchWorkspace":{"connectionId":connection,"revision":2,"modelId":"m1","modelFallbackPolicy":policy()}});
        let mut forwarder = test_forwarder(timeout, timeout);
        forwarder.model_fallback_ladder = policy();
        forwarder.timeout_triggers_model_fallback = true;
        forwarder
            .router
            .database()
            .save_provider("claude", &provider)
            .unwrap();
        Self {
            forwarder,
            provider,
            received,
            arrived,
            connection,
            server,
        }
    }

    async fn run(&self) -> Result<ForwardResult, ForwardError> {
        self.forwarder
            .forward_with_retry(
                &AppType::Claude,
                http::Method::POST,
                "/v1/messages",
                json!({"model":"m1","stream":false,"messages":[]}),
                HeaderMap::new(),
                Extensions::new(),
                vec![self.provider.clone()],
            )
            .await
    }

    fn requests(&self) -> Vec<Value> {
        let observed = super::super::model_observations::for_binding(
            "claude",
            &self.provider.id,
            &self.connection,
            2,
        )
        .unwrap();
        observed
            .events
            .iter()
            .map(|e| serde_json::to_value(e).unwrap())
            .filter(|e| e["type"] == "request")
            .collect()
    }
}

impl Drop for HangingUpstream {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[tokio::test]
async fn route_evidence_total_budget_and_all_deferred_match_the_wire() {
    let mut setup = HangingUpstream::new(Duration::from_millis(250)).await;
    setup.forwarder.route_attempt_limits.total_budget = Some(Duration::from_millis(100));
    assert!(setup.run().await.is_err());
    assert_eq!(*setup.received.lock().unwrap(), ["m1"]);
    let events = setup.requests();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["stop"], "budget");
    assert_eq!(events[0]["sent"], 1);
    assert_eq!(events[0]["allCandidatesFailed"], false);

    setup.forwarder.route_attempt_limits.total_budget = None;
    setup.received.lock().unwrap().clear();
    assert!(setup.run().await.is_err());
    assert_eq!(*setup.received.lock().unwrap(), ["m1", "m2"]);
    assert_eq!(setup.requests()[0]["allCandidatesFailed"], true);

    setup.received.lock().unwrap().clear();
    assert!(setup.run().await.is_err());
    assert!(setup.received.lock().unwrap().is_empty());
    let events = setup.requests();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["stop"], "all_deferred");
    assert_eq!(events[0]["sent"], 0);
    assert_eq!(events[0]["skipped"], 2);
    assert_eq!(events[0]["steps"][1]["cause"], "cooldown");
    assert_eq!(events[0]["allCandidatesFailed"], false);
}

#[tokio::test]
async fn route_evidence_overlapping_deadlines_do_not_blame_model_latency_for_total_budget() {
    let mut setup = HangingUpstream::new(Duration::from_millis(400)).await;
    setup.forwarder.route_attempt_limits.total_budget = Some(Duration::from_millis(600));
    let setup = Arc::new(setup);
    let task_setup = setup.clone();
    let task = tokio::spawn(async move { task_setup.run().await });
    tokio::time::timeout(Duration::from_secs(2), setup.arrived.notified())
        .await
        .expect("loopback request arrived before overlapping the deadlines");
    // A busy executor can observe both timers on the next poll. The inner
    // timeout may return first even though the total wall-clock budget expired.
    std::thread::sleep(Duration::from_millis(800));
    assert!(task.await.unwrap().is_err());
    assert_eq!(*setup.received.lock().unwrap(), ["m1"]);
    let events = setup.requests();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["stop"], "budget");
    assert_ne!(events[0]["cause"], "timeout");
    assert_ne!(events[0]["steps"][0]["cause"], "timeout");
    assert_eq!(events[0]["sent"], 1);
    assert_eq!(events[0]["allCandidatesFailed"], false);
}

#[tokio::test]
async fn route_evidence_cancelled_request_keeps_its_preparation_or_wire_count() {
    for before_send in [true, false] {
        let mut setup = HangingUpstream::new(Duration::from_secs(5)).await;
        let barrier = Arc::new(PreparationBarrier::default());
        if before_send {
            setup.forwarder.pre_auth_barrier = Some(barrier.clone());
        }
        let setup = Arc::new(setup);
        let task_setup = setup.clone();
        let task = tokio::spawn(async move { task_setup.run().await });
        if before_send {
            barrier.entered.notified().await;
        } else {
            setup.arrived.notified().await;
        }
        task.abort();
        assert!(task.await.err().unwrap().is_cancelled());
        let events = setup.requests();
        let sent = usize::from(!before_send);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["sent"], sent);
        assert_eq!(setup.received.lock().unwrap().len(), sent);
        assert_eq!(events[0]["result"], "cancelled");
        assert!(events[0]["stop"].is_null());
        assert_eq!(events[0]["allCandidatesFailed"], false);
    }
}

#[tokio::test]
async fn route_evidence_stream_body_error_after_first_output_preserves_accepted_request() {
    use axum::body::Body;
    use futures::stream;
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let release = Arc::new(tokio::sync::Notify::new());
    let disconnect = release.clone();
    let app = Router::new().route("/v1/messages", post(move || {
        let disconnect = disconnect.clone();
        async move {
            let output = Bytes::from_static(b"event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n");
            let body = stream::once(async { Ok::<_,std::io::Error>(output) }).chain(stream::once(async move {
                disconnect.notified().await;
                Err(std::io::Error::other("intentional upstream disconnect"))
            }));
            http::Response::builder().header("content-type","text/event-stream")
                .body(Body::from_stream(body)).unwrap()
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let connection = uuid::Uuid::new_v4().to_string();
    let mut provider = provider();
    provider.settings_config = json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"},
        "ccSwitchWorkspace":{"connectionId":connection,"revision":1,"modelId":"m1","modelFallbackPolicy":policy()}});
    let mut forwarder = test_forwarder(Duration::from_secs(2), Duration::from_secs(2));
    forwarder.model_fallback_ladder = policy();
    forwarder
        .router
        .database()
        .save_provider("claude", &provider)
        .unwrap();
    let accepted = forwarder
        .forward_with_retry(
            &AppType::Claude,
            http::Method::POST,
            "/v1/messages",
            json!({"model":"m1","stream":true,"messages":[]}),
            HeaderMap::new(),
            Extensions::new(),
            vec![provider.clone()],
        )
        .await
        .unwrap_or_else(|err| panic!("valid output must commit: {}", err.error));
    release.notify_one();
    assert!(accepted
        .response
        .bytes_with_limit(MAX_RESPONSE_BODY_BYTES)
        .await
        .is_err());
    let observed =
        super::super::model_observations::for_binding("claude", &provider.id, &connection, 1)
            .unwrap();
    assert_eq!(observed.events.len(), 1);
    assert_eq!(observed.records[0].outcome, "response_started");
    assert_eq!(
        serde_json::to_value(&observed.events[0]).unwrap()["result"],
        "primary_response"
    );
    server.abort();
}

#[tokio::test]
async fn route_evidence_counts_raw_header_transport_replay_after_upstream_close() {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::proxy::http_client::init(None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for first in [true, false] {
            let (socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(socket);
            let mut length = None;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).await.unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(s) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = Some(s.trim().parse::<usize>().unwrap());
                }
            }
            let mut body = vec![0; length.unwrap()];
            reader.read_exact(&mut body).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["model"],
                "m1"
            );
            if !first {
                let response =
                    json!({"id":"msg_test","type":"message","role":"assistant","model":"m1",
                    "content":[{"type":"text","text":"hello"}],"stop_reason":"end_turn",
                    "usage":{"input_tokens":1,"output_tokens":1}})
                    .to_string();
                let msg = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response);
                reader.into_inner().write_all(msg.as_bytes()).await.unwrap();
            }
        }
    });
    let connection = uuid::Uuid::new_v4().to_string();
    let mut provider = provider();
    provider.settings_config = json!({"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"fixture-only"},
        "ccSwitchWorkspace":{"connectionId":connection,"revision":1,"modelId":"m1","modelFallbackPolicy":policy()}});
    let mut forwarder = test_forwarder(Duration::from_secs(2), Duration::from_secs(2));
    forwarder.model_fallback_ladder = policy();
    forwarder
        .router
        .database()
        .save_provider("claude", &provider)
        .unwrap();
    let mut extensions = Extensions::new();
    extensions.insert(
        super::super::hyper_client::OriginalHeaderCases::from_raw_bytes(
            b"POST /v1/messages HTTP/1.1\r\nX-Fixture: 1\r\n\r\n",
        ),
    );
    let result = forwarder
        .forward_with_retry(
            &AppType::Claude,
            http::Method::POST,
            "/v1/messages",
            json!({"model":"m1","messages":[]}),
            HeaderMap::new(),
            extensions,
            vec![provider.clone()],
        )
        .await;
    assert!(result.is_ok());
    server.await.unwrap();
    let observed =
        super::super::model_observations::for_binding("claude", &provider.id, &connection, 1)
            .unwrap();
    let latest = serde_json::to_value(&observed.events[0]).unwrap();
    assert_eq!(observed.events.len(), 1);
    assert_eq!(latest["result"], "primary_response");
    assert_eq!(latest["sent"], 2);
    assert_eq!(latest["steps"][0]["disposition"], "failed");
    assert_eq!(latest["steps"][1]["disposition"], "response_started");
}
