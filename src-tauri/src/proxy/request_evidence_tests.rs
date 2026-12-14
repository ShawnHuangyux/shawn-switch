use super::*;
use serde_json::{json, Value};

struct Binding {
    provider: Provider,
    connection: String,
}

impl Binding {
    fn new() -> Self {
        let connection = uuid::Uuid::new_v4().to_string();
        Self {
            provider: Provider::with_id(
                connection.clone(),
                "Company".into(),
                json!({"ccSwitchWorkspace":{"connectionId":connection,"revision":1,"modelId":"a",
                    "modelFallbackPolicy":{"enabled":true,"chains":[{"primaryModel":"a","fallbackModels":["b","c"]}]}}}),
                None,
            ),
            connection,
        }
    }

    fn select(&self, evidence: &mut RequestEvidence, tier: usize) {
        evidence.select(
            "claude",
            &self.provider,
            &ModelFallbackPolicy::default(),
            tier,
            Some("a"),
        );
    }

    fn events(&self) -> Vec<Value> {
        model_observations::for_binding("claude", &self.provider.id, &self.connection, 1)
            .unwrap()
            .events
            .into_iter()
            .map(|e| serde_json::to_value(e).unwrap())
            .collect()
    }
}

fn fail(evidence: &mut RequestEvidence, model: &str, error: &ProxyError) {
    evidence.send(Some(model));
    evidence.complete_attempt(Some(model), Some(error), None, false);
}

fn accept(evidence: &mut RequestEvidence, model: &str) {
    evidence.send(Some(model));
    evidence.complete_attempt(Some(model), None, None, false);
}

#[test]
fn same_model_provider_switch_is_primary_and_does_not_inherit_other_binding_errors() {
    let (first, second) = (Binding::new(), Binding::new());
    let mut evidence = RequestEvidence::new();
    first.select(&mut evidence, 0);
    fail(
        &mut evidence,
        "a",
        &ProxyError::Timeout("private failure".into()),
    );
    second.select(&mut evidence, 0);
    accept(&mut evidence, "a");
    evidence.finish(true, false);
    assert!(first.events().is_empty());
    let events = second.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["result"], "primary_response");
    assert_eq!(events[0]["sent"], 1);
    assert!(events[0]["cause"].is_null());
    assert_eq!(events[0]["steps"].as_array().unwrap().len(), 1);
}

#[test]
fn mixed_binding_failure_does_not_assign_the_request_to_its_last_error() {
    let first = Binding::new();
    let second = Binding::new();
    let mut evidence = RequestEvidence::new();
    for binding in [&first, &second] {
        binding.select(&mut evidence, 0);
        fail(&mut evidence, "a", &ProxyError::Timeout("private".into()));
    }
    evidence.finish(false, false);
    assert!(first.events().is_empty() && second.events().is_empty());
}

#[test]
fn explicit_backup_without_a_planned_fallback_and_unknown_preparation_are_not_owned() {
    let binding = Binding::new();
    let mut evidence = RequestEvidence::new();
    binding.select(&mut evidence, 0);
    accept(&mut evidence, "b");
    evidence.finish(true, false);
    let mut evidence = RequestEvidence::new();
    binding.select(&mut evidence, 0);
    evidence.skipped(None, Cause::ProviderUnavailable);
    evidence.finish(false, false);
    let mut evidence = RequestEvidence::new();
    evidence.select(
        "claude",
        &binding.provider,
        &ModelFallbackPolicy::default(),
        1,
        Some("different-primary"),
    );
    accept(&mut evidence, "b");
    evidence.finish(true, false);
    assert!(binding.events().is_empty());
}

#[test]
fn cancellation_after_acceptance_preserves_accepted_response_and_bounded_repair_evidence() {
    let binding = Binding::new();
    let mut evidence = RequestEvidence::new();
    binding.select(&mut evidence, 0);
    for _ in 0..STEP_LIMIT {
        fail(
            &mut evidence,
            "a",
            &ProxyError::UpstreamError {
                status: 400,
                body: Some("unknown model fixture-secret".into()),
            },
        );
    }
    fail(&mut evidence, "a", &ProxyError::Timeout("private".into()));
    binding.select(&mut evidence, 1);
    fail(
        &mut evidence,
        "b",
        &ProxyError::UpstreamError {
            status: 404,
            body: Some(r#"{"error":{"code":"invalid_model","message":"fixture-secret"}}"#.into()),
        },
    );
    binding.select(&mut evidence, 2);
    accept(&mut evidence, "c");
    drop(evidence); // Caller went away while finalize_success was awaiting bookkeeping.
    let events = binding.events();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event["result"], "fallback_response");
    assert_eq!(event["cause"], "timeout");
    assert_eq!(event["lastFailure"], "model_rejected");
    assert_eq!(event["responseModel"], "c");
    assert_eq!(event["sent"], STEP_LIMIT + 3);
    assert_eq!(event["steps"].as_array().unwrap().len(), STEP_LIMIT);
    assert_eq!(event["steps"][0]["cause"], "unknown");
    assert_eq!(event["omitted"], 3);
    assert!(!event.to_string().contains("fixture-secret"));
}

#[test]
fn skipped_fallback_or_a_truncated_search_prevents_full_coverage_claim() {
    let binding = Binding::new();
    for stop in [
        Stop::AttemptCap,
        Stop::ScanLimit,
        Stop::DepthLimit,
        Stop::Budget,
        Stop::Exhausted,
    ] {
        let mut evidence = RequestEvidence::new();
        binding.select(&mut evidence, 0);
        fail(&mut evidence, "a", &ProxyError::Timeout("private".into()));
        binding.select(&mut evidence, 1);
        if stop == Stop::Exhausted {
            evidence.skipped(Some("b"), Cause::CircuitOpen);
        } else {
            fail(&mut evidence, "b", &ProxyError::Timeout("private".into()));
        }
        binding.select(&mut evidence, 2);
        fail(&mut evidence, "c", &ProxyError::Timeout("private".into()));
        evidence.stop = Some(stop);
        evidence.finish(false, false);
        assert_eq!(binding.events()[0]["allCandidatesFailed"], false);
    }
}
