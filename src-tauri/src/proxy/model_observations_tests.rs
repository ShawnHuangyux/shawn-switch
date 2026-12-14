use super::*;
use crate::proxy::model_latency::{LatencyChange, LatencyProfile};
use serde_json::json;

fn provider(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        "Company".into(),
        json!({
            "ccSwitchWorkspace":{"connectionId":"connection","revision":3,"modelId":"A",
                "modelFallbackPolicy":{"enabled":true,"chains":[{"primaryModel":"A","fallbackModels":["B"]}]}},
            "apiKey":"secret-not-in-records", "url":"https://example.test/?token=secret"
        }),
        None,
    )
}

fn scope() -> BindingScope {
    BindingScope::from_provider_with_ladder("codex", &provider("p"), &Default::default()).unwrap()
}

fn request(result: RequestResult, response: Option<&str>) -> RequestEvent {
    RequestEvent {
        request_id: next_request_id(),
        primary_model: Some("A".into()),
        result,
        response_model: response.map(str::to_owned),
        cause: None,
        last_failure: None,
        stop: None,
        sent: 1,
        skipped: 0,
        steps: vec![],
        omitted: 0,
        all_candidates_failed: false,
    }
}

#[test]
fn mixed_events_project_only_accepted_responses_and_follow_completion_order() {
    let mut store = Observations::default();
    let scope = scope();
    let slow_request = request(RequestResult::NoResponse, None);
    let early_id = slow_request.request_id;
    store.push(
        &scope,
        RouteEventKind::Request(request(RequestResult::FallbackResponse, Some("B"))),
    );
    store.push(&scope, RouteEventKind::Request(slow_request));
    store.push(
        &scope,
        RouteEventKind::Transition(TransitionEvent::new(
            "A",
            LatencyTransition {
                profile: LatencyProfile::StreamingReasoning,
                change: LatencyChange::PriorityRestored,
            },
        )),
    );
    let view = store.for_binding("codex", "p", "connection", 3);
    assert_eq!(view.records.len(), 1);
    assert_eq!(view.records[0].from_model.as_deref(), Some("A"));
    assert_eq!(view.records[0].to_model, "B");
    assert_eq!(view.records[0].outcome, "response_started");
    let payload = serde_json::to_value(&view).unwrap();
    let events = payload["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["profile"], "streaming_reasoning");
    assert_eq!(events[0]["type"], "transition");
    assert_eq!(events[0]["change"], "priority_restored");
    assert_eq!(events[1]["result"], "no_response");
    assert_eq!(events[1]["requestId"], early_id);
    assert_eq!(events[2]["id"], view.records[0].id);
    assert!(
        chrono::DateTime::parse_from_rfc3339(events[0]["occurredAt"].as_str().unwrap()).is_ok()
    );
    for forbidden in ["secret", "example.test", "ccSwitchWorkspace"] {
        assert!(!payload.to_string().contains(forbidden));
    }
}

#[test]
fn both_projections_share_capacity_and_scope() {
    let mut store = Observations::default();
    for _ in 0..CAPACITY + 5 {
        store.push(
            &scope(),
            RouteEventKind::Request(request(RequestResult::PrimaryResponse, Some("A"))),
        );
    }
    for (app, id, connection, revision) in [
        ("claude", "p", "connection", 3),
        ("codex", "new-op", "connection", 3),
        ("codex", "p", "", 3),
        ("codex", "p", "other", 3),
        ("codex", "p", "connection", 4),
    ] {
        let view = store.for_binding(app, id, connection, revision);
        assert!(view.records.is_empty() && view.events.is_empty());
    }
    let view = store.for_binding("codex", "p", "connection", 3);
    assert_eq!(view.events.len(), CAPACITY);
    assert_eq!(view.records.last().unwrap().id, 6);
}

#[test]
fn pinned_policy_overrides_legacy_ladder_and_rejects_url_shaped_models() {
    let mut p = provider("p");
    let ladder: ModelFallbackPolicy = serde_json::from_value(json!({
        "enabled":true,"chains":[{"primaryModel":" A ","fallbackModels":[" C "]}]
    }))
    .unwrap();
    let read = |p: &Provider| BindingScope::from_provider_with_ladder("codex", p, &ladder);
    assert!(!read(&p).unwrap().permits_model("C"));
    p.settings_config["ccSwitchWorkspace"]["modelFallbackPolicy"] = serde_json::Value::Null;
    assert!(read(&p).unwrap().fallback_models.is_empty());
    p.settings_config["ccSwitchWorkspace"]
        .as_object_mut()
        .unwrap()
        .remove("modelFallbackPolicy");
    assert!(read(&p).unwrap().permits_model("C"));
    p.settings_config["ccSwitchWorkspace"]["modelId"] = json!("https://example.test/?token=secret");
    assert!(read(&p).is_none());
    p.settings_config["ccSwitchWorkspace"]["modelId"] = json!("A");
    p.settings_config["ccSwitchWorkspace"]["modelFallbackPolicy"] =
        json!({"enabled":true, "chains":[{"primaryModel":"A", "fallbackModels":["B","B"]}]});
    assert!(read(&p).is_none());
    let mut unsafe_id = provider("https://example.test/?token=secret");
    assert!(read(&unsafe_id).is_none());
    unsafe_id.id = "p".into();
    unsafe_id.settings_config["ccSwitchWorkspace"]["connectionId"] =
        json!("id\nAuthorization: secret");
    assert!(read(&unsafe_id).is_none());
    p.settings_config = json!({"apiKey":"secret"});
    assert!(read(&p).is_none());
}

#[test]
fn bounded_details_keep_counts_and_reject_unknown_models_before_serialization() {
    let scope = BindingScope {
        provider: "step-limit-test".into(),
        ..scope()
    };
    let failed = Step {
        tier: 0,
        model: Some("A".into()),
        disposition: Disposition::Failed,
        cause: Some(Cause::Timeout),
    };
    let mut event = request(RequestResult::NoResponse, None);
    event.steps = vec![failed; STEP_LIMIT + 4];
    event.sent = STEP_LIMIT + 4;
    event.omitted = 1;
    record_request(&scope, event.clone());
    event.steps[0].model = Some("user-supplied-secret".into());
    record_request(&scope, event);
    record_transition(
        &scope,
        "unowned-model",
        LatencyTransition {
            profile: LatencyProfile::Streaming,
            change: LatencyChange::CoolingTimeout,
        },
    );
    let view = for_binding("codex", "step-limit-test", "connection", 3).unwrap();
    assert_eq!(view.events.len(), 1);
    assert!(view.records.is_empty());
    let RouteEventKind::Request(event) = &view.events[0].kind else {
        panic!("expected a request")
    };
    assert_eq!(
        (event.steps.len(), event.sent, event.omitted),
        (STEP_LIMIT, STEP_LIMIT + 4, 5)
    );
}

#[test]
fn transition_names_and_reasons_are_limited_to_the_latency_gate() {
    for (change, label, cause) in [
        (
            LatencyChange::CoolingTimeout,
            "cooling_started",
            Some("timeout"),
        ),
        (
            LatencyChange::CoolingSustainedSlow,
            "cooling_started",
            Some("sustained_slow"),
        ),
        (LatencyChange::ProbeProgress, "probe_progress", None),
        (LatencyChange::PriorityRestored, "priority_restored", None),
    ] {
        let dto = serde_json::to_value(TransitionEvent::new(
            "A",
            LatencyTransition {
                change,
                profile: LatencyProfile::NonStreaming,
            },
        ))
        .unwrap();
        assert_eq!(dto["change"], label);
        assert_eq!(dto["cause"].as_str(), cause);
        assert_eq!(dto["profile"], "non_streaming");
    }
}
