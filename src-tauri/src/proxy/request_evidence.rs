//! Request-local evidence. Only the accepting binding, or a failure with one
//! unambiguous binding, can receive a result. Never retain headers or errors.
use super::super::{
    model_latency::{LatencyDenial, LatencyTransition},
    model_observations::{
        self, BindingScope, Cause, Disposition, RequestEvent, RequestResult, Step, Stop, STEP_LIMIT,
    },
    ProxyError,
};
use crate::provider::{ModelFallbackPolicy, Provider};

const MAX_BINDINGS_PER_REQUEST: usize = 8;

struct BindingEvidence {
    scope: BindingScope,
    event: RequestEvent,
    failed_models: Vec<String>,
    observed: bool,
}

impl BindingEvidence {
    fn new(scope: BindingScope, request_id: u64) -> Self {
        let event = RequestEvent {
            request_id,
            primary_model: Some(scope.primary_model.clone()),
            response_model: None,
            result: RequestResult::NoResponse,
            cause: None,
            last_failure: None,
            stop: None,
            sent: 0,
            skipped: 0,
            steps: Vec::new(),
            omitted: 0,
            all_candidates_failed: false,
        };
        Self {
            scope,
            event,
            failed_models: Vec::new(),
            observed: false,
        }
    }

    fn primary_cause(&mut self, cause: Cause) {
        self.event.cause = Some(match self.event.cause {
            Some(previous) if previous != cause => Cause::MultiplePriorityRoutes,
            _ => cause,
        });
    }

    fn covers_chain(&self) -> bool {
        !self.scope.fallback_models.is_empty()
            && self.event.skipped == 0
            && self.failed_models.contains(&self.scope.primary_model)
            && self
                .scope
                .fallback_models
                .iter()
                .all(|m| self.failed_models.contains(m))
    }
}

pub(super) struct RequestEvidence {
    id: u64,
    bindings: Vec<BindingEvidence>,
    active: Option<usize>,
    foreign_route: bool,
    tier: usize,
    known_tier: bool,
    wire_pending: bool,
    route_cause: Option<Cause>,
    details: usize,
    pub(super) stop: Option<Stop>,
    finished: bool,
}

impl RequestEvidence {
    pub(super) fn new() -> Self {
        Self {
            id: model_observations::next_request_id(),
            bindings: Vec::new(),
            active: None,
            foreign_route: false,
            tier: 0,
            known_tier: false,
            wire_pending: false,
            route_cause: None,
            details: 0,
            stop: None,
            finished: false,
        }
    }

    pub(super) fn select(
        &mut self,
        app: &str,
        provider: &Provider,
        policy: &ModelFallbackPolicy,
        tier: usize,
        ladder_primary: Option<&str>,
    ) {
        self.finish_route();
        self.tier = tier;
        self.active = None;
        self.known_tier = false;
        self.wire_pending = false;
        let Some(scope) = BindingScope::from_provider_with_ladder(app, provider, policy) else {
            self.foreign_route = true;
            return;
        };
        self.known_tier = tier == 0 || ladder_primary == Some(&scope.primary_model);
        if let Some(index) = self.bindings.iter().position(|b| b.scope == scope) {
            self.active = Some(index);
        } else if self.bindings.len() < MAX_BINDINGS_PER_REQUEST {
            self.active = Some(self.bindings.len());
            self.bindings.push(BindingEvidence::new(scope, self.id));
        } else {
            self.foreign_route = true;
        }
    }

    fn binding_for(&self, model: Option<&str>) -> Option<usize> {
        let index = self.active?;
        let scope = &self.bindings[index].scope;
        let matches = match (self.tier, model) {
            (_, None) => false, // A provider alone cannot prove which model the client requested.
            (0, Some(model)) => model == scope.primary_model,
            (tier, Some(model)) => scope
                .fallback_models
                .get(tier - 1)
                .is_some_and(|m| m == model),
        };
        (self.known_tier && matches).then_some(index)
    }

    pub(super) fn prepared(&mut self, model: &str) {
        if let Some(index) = self.binding_for(Some(model)) {
            self.bindings[index].observed = true;
        }
    }

    pub(super) fn send(&mut self, model: Option<&str>) {
        self.wire_pending = true;
        if let Some(index) = model.and_then(|m| self.binding_for(Some(m))) {
            self.bindings[index].observed = true;
            self.bindings[index].event.sent += 1;
        }
    }

    fn add_step(
        &mut self,
        index: usize,
        model: Option<&str>,
        disposition: Disposition,
        cause: Option<Cause>,
    ) {
        let event = &mut self.bindings[index].event;
        if self.details < STEP_LIMIT {
            event.steps.push(Step {
                model: model.map(str::to_owned),
                disposition,
                cause,
                tier: self.tier,
            });
            self.details += 1;
        } else {
            event.omitted += 1;
        }
    }

    pub(super) fn skipped(&mut self, model: Option<&str>, cause: Cause) {
        let Some(index) = self.binding_for(model) else {
            return;
        };
        let binding = &mut self.bindings[index];
        binding.observed = true;
        binding.event.skipped += 1;
        if self.tier == 0 {
            self.route_cause = Some(cause);
        }
        self.add_step(index, model, Disposition::Skipped, Some(cause));
    }

    pub(super) fn complete_attempt(
        &mut self,
        model: Option<&str>,
        error: Option<&ProxyError>,
        denial: Option<LatencyDenial>,
        budget_expired: bool,
    ) {
        let was_sent = std::mem::take(&mut self.wire_pending);
        if budget_expired {
            self.stop = Some(Stop::Budget);
        }
        let Some(index) = self.binding_for(model) else {
            return;
        };
        if let Some(error) = error {
            let cause = match (denial, error) {
                (Some(LatencyDenial::Cooldown), _) => Cause::Cooldown,
                (Some(LatencyDenial::ProbeInFlight), _) => Cause::ProbeInFlight,
                (_, ProxyError::ModelCircuitOpen(_)) => Cause::CircuitOpen,
                (_, ProxyError::Timeout(_)) if was_sent && !budget_expired => Cause::Timeout,
                (_, ProxyError::UpstreamError { .. })
                    if was_sent
                        && super::super::model_fallback::has_structured_model_error(error) =>
                {
                    Cause::ModelRejected
                }
                (
                    _,
                    ProxyError::UpstreamError {
                        status: 500..=599, ..
                    },
                ) => Cause::ProviderUnavailable,
                _ => Cause::Unknown,
            };
            if !was_sent {
                self.skipped(model, cause);
                return;
            }
            let binding = &mut self.bindings[index];
            if let Some(model) = model {
                if !binding.failed_models.iter().any(|m| m == model) {
                    binding.failed_models.push(model.into());
                }
            }
            if self.tier == 0 {
                self.route_cause = Some(cause);
            }
            binding.event.last_failure = Some(cause);
            self.add_step(index, model, Disposition::Failed, Some(cause));
        } else {
            let event = &mut self.bindings[index].event;
            event.result = if self.tier == 0 {
                RequestResult::PrimaryResponse
            } else {
                RequestResult::FallbackResponse
            };
            event.response_model = model.map(str::to_owned);
            if self.tier == 0 {
                event.cause = None;
            }
            self.add_step(index, model, Disposition::ResponseStarted, None);
        }
    }

    pub(super) fn transition(&self, model: &str, transition: LatencyTransition) {
        if let Some(index) = self.binding_for(Some(model)) {
            model_observations::record_transition(&self.bindings[index].scope, model, transition);
        }
    }

    fn finish_route(&mut self) {
        if let (Some(index), Some(cause)) = (self.active, self.route_cause.take()) {
            if self.bindings[index].event.response_model.is_none() {
                self.bindings[index].primary_cause(cause);
            }
        }
    }

    pub(super) fn finish(&mut self, response: bool, cancelled: bool) {
        self.finish_route();
        self.finished = true;
        let selected = if response {
            self.active
                .filter(|&i| self.bindings[i].event.response_model.is_some())
        } else if self.bindings.len() == 1 && !self.foreign_route {
            Some(0)
        } else {
            None
        };
        let Some(index) = selected else { return };
        let mut binding = self.bindings.swap_remove(index);
        if !binding.observed {
            return;
        }
        if !response {
            if cancelled {
                binding.event.result = RequestResult::Cancelled;
                binding.event.cause = None;
                binding.event.stop = None;
            } else {
                let stop = self.stop.unwrap_or(Stop::RequestStopped);
                binding.event.stop = Some(stop);
                binding.event.all_candidates_failed =
                    stop == Stop::Exhausted && binding.covers_chain();
                if binding.event.cause.is_none() {
                    binding.event.cause = binding.event.last_failure;
                }
            }
        }
        model_observations::record_request(&binding.scope, binding.event);
    }
}

impl Drop for RequestEvidence {
    fn drop(&mut self) {
        // Axum can drop the in-flight forwarding future when the caller goes away.
        if !self.finished {
            let accepted = self
                .active
                .is_some_and(|index| self.bindings[index].event.response_model.is_some());
            self.finish(accepted, !std::thread::panicking());
        }
    }
}

#[cfg(test)]
#[path = "request_evidence_tests.rs"]
mod tests;
