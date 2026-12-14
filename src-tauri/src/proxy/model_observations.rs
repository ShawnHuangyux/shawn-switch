//! Bounded, process-local workspace routing evidence. Accepted streaming responses
//! reflect the start of the response, regardless of what happens to its body later.
use super::model_latency::{LatencyChange, LatencyProfile, LatencyTransition};
use crate::provider::{ModelFallbackPolicy, Provider};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub(crate) use super::model_fallback::RouteStop as Stop;
const CAPACITY: usize = 100;
pub(crate) const STEP_LIMIT: usize = 8;

pub(crate) fn next_request_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BindingScope {
    app: String,
    provider: String,
    connection: String,
    revision: u64,
    pub primary_model: String,
    pub fallback_models: Vec<String>,
}

impl BindingScope {
    pub fn from_provider_with_ladder(
        app: &str,
        provider: &Provider,
        ladder: &ModelFallbackPolicy,
    ) -> Option<Self> {
        let reference = provider
            .settings_config
            .get("ccSwitchWorkspace")?
            .as_object()?;
        let connection = reference.get("connectionId")?.as_str()?;
        let primary = reference.get("modelId")?.as_str()?.trim();
        if !matches!(app, "codex" | "claude" | "claude-desktop" | "hermes")
            || !safe_id(&provider.id)
            || !safe_id(connection)
            || !safe_id(primary)
        {
            return None;
        }
        // Legacy projections inherit the resolved app policy. Explicit null disables it.
        let pinned: Option<ModelFallbackPolicy>;
        let policy = match reference.get("modelFallbackPolicy") {
            Some(value) => {
                pinned = Option::<ModelFallbackPolicy>::deserialize(value).ok()?;
                pinned.as_ref()
            }
            None => Some(ladder),
        };
        if let Some(policy) = policy {
            policy.validate().ok()?;
        }
        let mut fallback_models = Vec::new();
        if let Some(chain) = policy
            .filter(|p| p.enabled)
            .and_then(|p| p.chain_for(primary))
        {
            for model in &chain.fallback_models {
                let model = model.trim();
                if !safe_id(model) {
                    return None;
                }
                fallback_models.push(model.to_owned());
            }
        }
        Some(Self {
            app: app.into(),
            provider: provider.id.clone(),
            connection: connection.into(),
            revision: reference.get("revision")?.as_u64()?,
            primary_model: primary.into(),
            fallback_models,
        })
    }

    pub fn permits_model(&self, model: &str) -> bool {
        self.primary_model == model || self.fallback_models.iter().any(|m| m == model)
    }
}

fn safe_id(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 256
        && !model.contains("://")
        && !model.contains(['?', '#'])
        && !model.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Timeout,
    SustainedSlow,
    Cooldown,
    ProbeInFlight,
    CircuitOpen,
    ModelRejected,
    ProviderUnavailable,
    MultiplePriorityRoutes,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestResult {
    PrimaryResponse,
    FallbackResponse,
    NoResponse,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Failed,
    Skipped,
    ResponseStarted,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub tier: usize,
    pub model: Option<String>,
    pub disposition: Disposition,
    pub cause: Option<Cause>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestEvent {
    pub request_id: u64,
    pub primary_model: Option<String>,
    pub result: RequestResult,
    pub response_model: Option<String>,
    pub cause: Option<Cause>,
    pub last_failure: Option<Cause>,
    pub stop: Option<Stop>,
    pub sent: usize,
    pub skipped: usize,
    pub steps: Vec<Step>,
    pub omitted: usize,
    pub all_candidates_failed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum RouteChange {
    CoolingStarted,
    ProbeProgress,
    PriorityRestored,
}

#[derive(Clone, Debug, Serialize)]
pub struct TransitionEvent {
    model: String,
    profile: LatencyProfile,
    change: RouteChange,
    cause: Option<Cause>,
}

impl TransitionEvent {
    fn new(model: &str, transition: LatencyTransition) -> Self {
        let (change, cause) = match transition.change {
            LatencyChange::CoolingTimeout => (RouteChange::CoolingStarted, Some(Cause::Timeout)),
            LatencyChange::CoolingSustainedSlow => {
                (RouteChange::CoolingStarted, Some(Cause::SustainedSlow))
            }
            LatencyChange::ProbeProgress => (RouteChange::ProbeProgress, None),
            LatencyChange::PriorityRestored => (RouteChange::PriorityRestored, None),
        };
        Self {
            model: model.into(),
            profile: transition.profile,
            change,
            cause,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RouteEventKind {
    Request(RequestEvent),
    Transition(TransitionEvent),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteEvent {
    pub id: u64,
    pub occurred_at: String,
    #[serde(flatten)]
    pub kind: RouteEventKind,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelObservation {
    pub id: u64,
    pub app_id: String,
    pub connection_id: String,
    pub revision: u64,
    pub provider_id: String,
    pub from_model: Option<String>,
    pub to_model: String,
    pub occurred_at: String,
    pub kind: &'static str,
    pub reason: &'static str,
    pub outcome: &'static str,
}

#[derive(Debug, Default, Serialize)]
pub struct WorkspaceReliability {
    pub records: Vec<ModelObservation>,
    pub events: Vec<RouteEvent>,
}

#[derive(Default)]
struct Observations {
    sequence: u64,
    entries: VecDeque<(BindingScope, RouteEvent)>,
}

impl Observations {
    fn push(&mut self, scope: &BindingScope, kind: RouteEventKind) {
        self.sequence = self.sequence.saturating_add(1);
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back((
            scope.clone(),
            RouteEvent {
                id: self.sequence,
                occurred_at: chrono::Utc::now().to_rfc3339(),
                kind,
            },
        ));
    }

    fn for_binding(
        &self,
        app: &str,
        provider: &str,
        connection: &str,
        revision: u64,
    ) -> WorkspaceReliability {
        let mut result = WorkspaceReliability::default();
        for (scope, event) in self.entries.iter().rev().filter(|(s, _)| {
            s.app == app
                && s.provider == provider
                && s.connection == connection
                && s.revision == revision
        }) {
            if let Some(record) = accepted_response(scope, event) {
                result.records.push(record);
            }
            result.events.push(event.clone());
        }
        result
    }
}

fn accepted_response(scope: &BindingScope, event: &RouteEvent) -> Option<ModelObservation> {
    let RouteEventKind::Request(request) = &event.kind else {
        return None;
    };
    let (kind, reason, from_model) = match request.result {
        RequestResult::PrimaryResponse => ("primary", "primary_response", None),
        RequestResult::FallbackResponse => (
            "fallback",
            "priority_route_unavailable",
            request.primary_model.clone(),
        ),
        RequestResult::NoResponse | RequestResult::Cancelled => return None,
    };
    Some(ModelObservation {
        id: event.id,
        app_id: scope.app.clone(),
        connection_id: scope.connection.clone(),
        revision: scope.revision,
        provider_id: scope.provider.clone(),
        from_model,
        to_model: request.response_model.clone()?,
        occurred_at: event.occurred_at.clone(),
        kind,
        reason,
        outcome: "response_started",
    })
}

fn registry() -> &'static Mutex<Observations> {
    static REGISTRY: OnceLock<Mutex<Observations>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Observations::default()))
}

pub(crate) fn record_request(scope: &BindingScope, mut event: RequestEvent) {
    if event
        .primary_model
        .as_deref()
        .is_some_and(|model| model != scope.primary_model)
        || event
            .response_model
            .as_deref()
            .is_some_and(|model| !scope.permits_model(model))
        || event.steps.iter().any(|step| {
            step.model
                .as_deref()
                .is_some_and(|model| !scope.permits_model(model))
        })
    {
        return;
    }
    event.omitted = event
        .omitted
        .saturating_add(event.steps.len().saturating_sub(STEP_LIMIT));
    event.steps.truncate(STEP_LIMIT);
    if let Ok(mut store) = registry().lock() {
        store.push(scope, RouteEventKind::Request(event));
    }
}

pub(crate) fn record_transition(scope: &BindingScope, model: &str, transition: LatencyTransition) {
    if scope.permits_model(model) {
        if let Ok(mut store) = registry().lock() {
            store.push(
                scope,
                RouteEventKind::Transition(TransitionEvent::new(model, transition)),
            );
        }
    }
}

pub(crate) fn for_binding(
    app: &str,
    provider: &str,
    connection: &str,
    revision: u64,
) -> Result<WorkspaceReliability, String> {
    registry()
        .lock()
        .map(|store| store.for_binding(app, provider, connection, revision))
        .map_err(|_| "模型响应记录暂时无法读取".into())
}

#[cfg(test)]
#[path = "model_observations_tests.rs"]
mod tests;
