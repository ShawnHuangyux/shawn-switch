//! Request-driven latency suppression. No background probes or persisted routing preference.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A safe description of the thresholds used by a route. Its internal route key
/// can contain provider/configuration identity and must never be sent to IPC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LatencyProfile {
    Streaming,
    StreamingReasoning,
    NonStreaming,
    NonStreamingReasoning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LatencyDenial {
    Cooldown,
    ProbeInFlight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LatencyChange {
    CoolingTimeout,
    CoolingSustainedSlow,
    ProbeProgress,
    PriorityRestored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LatencyTransition {
    pub profile: LatencyProfile,
    pub change: LatencyChange,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelLatencyPolicy {
    pub soft_limit: Duration,
    pub hard_limit: Duration,
    cooldown: Duration,
    profile: LatencyProfile,
}

impl ModelLatencyPolicy {
    pub fn for_request(streaming: bool, reasoning: bool) -> Self {
        let (profile, soft, hard) = match (streaming, reasoning) {
            (true, false) => (LatencyProfile::Streaming, 8, 20),
            (true, true) => (LatencyProfile::StreamingReasoning, 20, 60),
            (false, false) => (LatencyProfile::NonStreaming, 45, 120),
            (false, true) => (LatencyProfile::NonStreamingReasoning, 90, 240),
        };
        Self {
            soft_limit: Duration::from_secs(soft),
            hard_limit: Duration::from_secs(hard),
            cooldown: Duration::from_secs(30),
            profile,
        }
    }
}

pub(crate) enum ModelLatencyOutcome {
    Success(Duration),
    Timeout,
    Neutral,
}

#[derive(Clone)]
pub(crate) struct ModelLatencyRegistry {
    inner: Arc<RegistryInner>,
}

struct RegistryInner {
    routes: Mutex<HashMap<String, Arc<Mutex<RouteState>>>>,
    clock: Arc<dyn Fn() -> Instant + Send + Sync>,
    capacity: usize,
    ttl: Duration,
}

struct RouteState {
    retained: bool,
    generation: u64,
    active: usize,
    last_used: Instant,
    mode: RouteMode,
}

#[derive(Clone, Copy)]
enum RouteMode {
    Healthy {
        slow_successes: u8,
    },
    Cooling {
        retry_at: Instant,
        fast_probes: u8,
        probe_active: bool,
    },
}

pub(crate) struct ModelLatencyPermit {
    registry: Arc<RegistryInner>,
    route: Arc<Mutex<RouteState>>,
    policy: ModelLatencyPolicy,
    generation: u64,
    probe: bool,
    finished: bool,
}

impl ModelLatencyRegistry {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RegistryInner {
                routes: Mutex::new(HashMap::new()),
                clock: Arc::new(Instant::now),
                capacity: 1024,
                ttl: Duration::from_secs(3600),
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_clock(clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        Self {
            inner: Arc::new(RegistryInner {
                routes: Mutex::new(HashMap::new()),
                clock,
                capacity: 1024,
                ttl: Duration::from_secs(3600),
            }),
        }
    }

    pub fn acquire(
        &self,
        key: String,
        policy: ModelLatencyPolicy,
    ) -> Result<ModelLatencyPermit, LatencyDenial> {
        let now = (self.inner.clock)();
        let mut routes = self.inner.routes.lock().unwrap();
        if !routes.contains_key(&key) {
            routes.retain(|_, route| {
                let route = route.lock().unwrap();
                route.active > 0 || now.saturating_duration_since(route.last_used) < self.inner.ttl
            });
            if routes.len() >= self.inner.capacity {
                let oldest_idle = routes
                    .iter()
                    .filter_map(|(key, route)| {
                        let route = route.lock().unwrap();
                        (route.active == 0).then(|| (key.clone(), route.last_used))
                    })
                    .min_by_key(|(_, last_used)| *last_used);
                if let Some((oldest_key, _)) = oldest_idle {
                    routes.remove(&oldest_key);
                }
            }
        }
        let route = routes.get(&key).cloned().unwrap_or_else(|| {
            let retained = routes.len() < self.inner.capacity;
            let route = Arc::new(Mutex::new(RouteState {
                retained,
                generation: 0,
                active: 0,
                last_used: now,
                mode: RouteMode::Healthy { slow_successes: 0 },
            }));
            // When every cached key is busy, admit this one without retaining it.
            // Active probe leases are never evicted, so capacity pressure cannot
            // accidentally release the single-probe restriction on another key.
            if retained {
                routes.insert(key, route.clone());
            }
            route
        });
        let mut state = route.lock().unwrap();
        let probe = match &mut state.mode {
            RouteMode::Healthy { .. } => false,
            RouteMode::Cooling {
                retry_at,
                probe_active,
                ..
            } => {
                if *probe_active {
                    return Err(LatencyDenial::ProbeInFlight);
                }
                if now < *retry_at {
                    return Err(LatencyDenial::Cooldown);
                }
                *probe_active = true;
                true
            }
        };
        state.active += 1;
        state.last_used = now;
        let generation = state.generation;
        drop(state);
        Ok(ModelLatencyPermit {
            registry: self.inner.clone(),
            route,
            policy,
            generation,
            probe,
            finished: false,
        })
    }
}

impl ModelLatencyPermit {
    pub fn is_probe(&self) -> bool {
        self.probe
    }

    pub fn complete(mut self, outcome: ModelLatencyOutcome) -> Option<LatencyTransition> {
        self.finish(outcome)
    }

    fn finish(&mut self, outcome: ModelLatencyOutcome) -> Option<LatencyTransition> {
        let now = (self.registry.clock)();
        let mut state = self.route.lock().unwrap();
        state.active = state.active.saturating_sub(1);
        state.last_used = now;
        self.finished = true;
        // Earlier concurrent requests cannot overturn a more recent timeout,
        // nor reset its cooldown with a late completion.
        if !state.retained || state.generation != self.generation {
            return None;
        }
        let cooling = |fast_probes| RouteMode::Cooling {
            retry_at: now + self.policy.cooldown,
            fast_probes,
            probe_active: false,
        };
        let mut change = None;
        state.mode = match (state.mode, outcome) {
            (mode, ModelLatencyOutcome::Timeout) => {
                if matches!(mode, RouteMode::Healthy { .. }) {
                    change = Some(LatencyChange::CoolingTimeout);
                }
                state.generation = state.generation.wrapping_add(1);
                cooling(0)
            }
            (RouteMode::Healthy { slow_successes }, ModelLatencyOutcome::Success(elapsed)) => {
                if elapsed < self.policy.soft_limit {
                    RouteMode::Healthy { slow_successes: 0 }
                } else if slow_successes >= 1 {
                    change = Some(LatencyChange::CoolingSustainedSlow);
                    state.generation = state.generation.wrapping_add(1);
                    cooling(0)
                } else {
                    RouteMode::Healthy {
                        slow_successes: slow_successes + 1,
                    }
                }
            }
            (RouteMode::Cooling { fast_probes, .. }, ModelLatencyOutcome::Success(elapsed))
                if self.probe =>
            {
                if elapsed >= self.policy.soft_limit {
                    cooling(0)
                } else if fast_probes >= 1 {
                    change = Some(LatencyChange::PriorityRestored);
                    state.generation = state.generation.wrapping_add(1);
                    RouteMode::Healthy { slow_successes: 0 }
                } else {
                    change = Some(LatencyChange::ProbeProgress);
                    cooling(fast_probes + 1)
                }
            }
            (RouteMode::Cooling { .. }, ModelLatencyOutcome::Neutral) if self.probe => cooling(0),
            (mode, _) => mode,
        };
        change.map(|change| LatencyTransition {
            profile: self.policy.profile,
            change,
        })
    }
}

impl Drop for ModelLatencyPermit {
    fn drop(&mut self) {
        if !self.finished {
            self.finish(ModelLatencyOutcome::Neutral);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn fixture(capacity: usize) -> (ModelLatencyRegistry, Arc<AtomicU64>) {
        let tick = Arc::new(AtomicU64::new(0));
        let clock_tick = tick.clone();
        let start = Instant::now();
        let registry = ModelLatencyRegistry {
            inner: Arc::new(RegistryInner {
                routes: Mutex::new(HashMap::new()),
                clock: Arc::new(move || {
                    start + Duration::from_secs(clock_tick.load(Ordering::SeqCst))
                }),
                capacity,
                ttl: Duration::from_secs(3600),
            }),
        };
        (registry, tick)
    }

    fn acquire(registry: &ModelLatencyRegistry, key: &str) -> ModelLatencyPermit {
        registry
            .acquire(key.into(), ModelLatencyPolicy::for_request(true, false))
            .expect("route admitted")
    }

    fn slow(registry: &ModelLatencyRegistry, key: &str) {
        acquire(registry, key).complete(ModelLatencyOutcome::Success(Duration::from_secs(9)));
    }

    #[test]
    fn emits_transitions_only_for_current_admitted_profile() {
        let (registry, tick) = fixture(10);
        let policy = ModelLatencyPolicy::for_request(true, true);
        let acquire = || registry.acquire("reasoning".into(), policy);
        let stale = acquire().unwrap();
        let transition = |change| {
            Some(LatencyTransition {
                profile: LatencyProfile::StreamingReasoning,
                change,
            })
        };
        assert_eq!(
            acquire().unwrap().complete(ModelLatencyOutcome::Timeout),
            transition(LatencyChange::CoolingTimeout)
        );
        assert_eq!(
            stale.complete(ModelLatencyOutcome::Success(Duration::ZERO)),
            None
        );
        assert_eq!(acquire().err(), Some(LatencyDenial::Cooldown));
        tick.store(30, Ordering::SeqCst);
        let first = acquire().unwrap();
        assert_eq!(acquire().err(), Some(LatencyDenial::ProbeInFlight));
        assert_eq!(
            first.complete(ModelLatencyOutcome::Success(Duration::ZERO)),
            transition(LatencyChange::ProbeProgress)
        );
        tick.store(60, Ordering::SeqCst);
        assert_eq!(
            acquire()
                .unwrap()
                .complete(ModelLatencyOutcome::Success(Duration::ZERO)),
            transition(LatencyChange::PriorityRestored)
        );
        assert_eq!(
            acquire()
                .unwrap()
                .complete(ModelLatencyOutcome::Success(Duration::ZERO)),
            None
        );
    }

    #[test]
    fn second_slow_response_enters_cooling_without_publishing_neutral_or_repeated_entries() {
        let (registry, tick) = fixture(10);
        let slow = || ModelLatencyOutcome::Success(Duration::from_secs(8));
        assert_eq!(acquire(&registry, "plain").complete(slow()), None);
        assert_eq!(
            acquire(&registry, "plain").complete(slow()),
            Some(LatencyTransition {
                change: LatencyChange::CoolingSustainedSlow,
                profile: LatencyProfile::Streaming
            })
        );
        tick.store(30, Ordering::SeqCst);
        assert_eq!(
            acquire(&registry, "plain").complete(ModelLatencyOutcome::Timeout),
            None
        );
        tick.store(60, Ordering::SeqCst);
        assert_eq!(
            acquire(&registry, "plain").complete(ModelLatencyOutcome::Neutral),
            None
        );
        assert_eq!(
            acquire(&registry, "other").complete(ModelLatencyOutcome::Success(Duration::ZERO)),
            None
        );
    }

    #[test]
    fn sustained_slowness_suppresses_but_one_slow_answer_does_not() {
        let (registry, _) = fixture(10);
        slow(&registry, "primary");
        drop(acquire(&registry, "primary"));
        slow(&registry, "primary");
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        assert!(!acquire(&registry, "backup").is_probe());
    }

    #[test]
    fn timeout_suppresses_and_two_fast_probes_restore_priority() {
        let (registry, tick) = fixture(10);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        tick.store(30, Ordering::SeqCst);
        let first = acquire(&registry, "primary");
        assert!(first.is_probe());
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        first.complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        tick.store(60, Ordering::SeqCst);
        let second = acquire(&registry, "primary");
        assert!(second.is_probe());
        second.complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        assert!(!acquire(&registry, "primary").is_probe());
    }

    #[test]
    fn fast_success_resets_slow_streak_and_neutral_is_not_latency_evidence() {
        let (registry, _) = fixture(10);
        slow(&registry, "primary");
        acquire(&registry, "primary")
            .complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        slow(&registry, "primary");
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Neutral);
        assert!(!acquire(&registry, "primary").is_probe());
    }

    #[test]
    fn cancelled_probe_releases_lease_with_cooldown() {
        let (registry, tick) = fixture(10);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        tick.store(30, Ordering::SeqCst);
        drop(acquire(&registry, "primary"));
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        tick.store(60, Ordering::SeqCst);
        assert!(acquire(&registry, "primary").is_probe());
    }

    #[test]
    fn stale_concurrent_success_does_not_clear_a_new_suppression() {
        let (registry, tick) = fixture(10);
        let older = acquire(&registry, "primary");
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        older.complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        tick.store(30, Ordering::SeqCst);
        assert!(acquire(&registry, "primary").is_probe());
    }

    #[test]
    fn slow_probe_resets_recovery_streak_without_starving_other_models() {
        let (registry, tick) = fixture(10);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        tick.store(30, Ordering::SeqCst);
        acquire(&registry, "primary")
            .complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        tick.store(60, Ordering::SeqCst);
        slow(&registry, "primary");
        tick.store(90, Ordering::SeqCst);
        acquire(&registry, "primary")
            .complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        assert!(!acquire(&registry, "other-profile").is_probe());
    }

    #[test]
    fn uncached_route_under_capacity_pressure_cannot_announce_cooling() {
        let (registry, _) = fixture(1);
        let _busy = acquire(&registry, "busy");
        let temporary = acquire(&registry, "other");
        assert_eq!(temporary.complete(ModelLatencyOutcome::Timeout), None);
        assert!(!acquire(&registry, "other").is_probe());
    }

    #[test]
    fn cache_stays_bounded_and_does_not_evict_inflight_probes() {
        let (registry, tick) = fixture(1);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        tick.store(30, Ordering::SeqCst);
        let probe = acquire(&registry, "primary");
        drop(acquire(&registry, "other"));
        assert_eq!(registry.inner.routes.lock().unwrap().len(), 1);
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        drop(probe);
        drop(acquire(&registry, "new"));
        assert_eq!(registry.inner.routes.lock().unwrap().len(), 1);
        tick.store(4000, Ordering::SeqCst);
        drop(acquire(&registry, "after-expiry"));
        assert_eq!(registry.inner.routes.lock().unwrap().len(), 1);
    }

    #[test]
    fn profiles_allow_more_time_for_reasoning_and_non_streaming() {
        let plain = ModelLatencyPolicy::for_request(true, false);
        let reasoning = ModelLatencyPolicy::for_request(true, true);
        let buffered = ModelLatencyPolicy::for_request(false, false);
        let buffered_reasoning = ModelLatencyPolicy::for_request(false, true);
        assert_eq!(plain.soft_limit, Duration::from_secs(8));
        assert_eq!(plain.hard_limit, Duration::from_secs(20));
        assert!(reasoning.hard_limit > plain.hard_limit);
        assert!(buffered.hard_limit > reasoning.hard_limit);
        assert!(buffered_reasoning.hard_limit > buffered.hard_limit);
    }

    #[test]
    fn rejections_do_not_extend_cooldown_and_clones_share_health() {
        let (registry, tick) = fixture(10);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        let clone = registry.clone();
        for second in [1, 10, 29] {
            tick.store(second, Ordering::SeqCst);
            assert!(clone
                .acquire(
                    "primary".into(),
                    ModelLatencyPolicy::for_request(true, false)
                )
                .is_err());
        }
        tick.store(30, Ordering::SeqCst);
        assert!(acquire(&clone, "primary").is_probe());
    }

    #[test]
    fn neutral_probe_breaks_the_consecutive_recovery_streak() {
        let (registry, tick) = fixture(10);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        tick.store(30, Ordering::SeqCst);
        acquire(&registry, "primary")
            .complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        tick.store(60, Ordering::SeqCst);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Neutral);
        tick.store(90, Ordering::SeqCst);
        acquire(&registry, "primary")
            .complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        tick.store(120, Ordering::SeqCst);
        acquire(&registry, "primary")
            .complete(ModelLatencyOutcome::Success(Duration::from_secs(1)));
        assert!(!acquire(&registry, "primary").is_probe());
    }

    #[test]
    fn stale_cancellation_cannot_release_a_new_probe() {
        let (registry, tick) = fixture(10);
        let old = acquire(&registry, "primary");
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        tick.store(30, Ordering::SeqCst);
        let probe = acquire(&registry, "primary");
        drop(old);
        assert!(registry
            .acquire(
                "primary".into(),
                ModelLatencyPolicy::for_request(true, false)
            )
            .is_err());
        drop(probe);
    }

    #[test]
    fn concurrent_recovery_admits_only_one_probe() {
        let (registry, tick) = fixture(10);
        acquire(&registry, "primary").complete(ModelLatencyOutcome::Timeout);
        tick.store(30, Ordering::SeqCst);
        let start = Arc::new(std::sync::Barrier::new(8));
        let acquired = Arc::new(std::sync::Barrier::new(8));
        let handles = (0..8)
            .map(|_| {
                let registry = registry.clone();
                let start = start.clone();
                let acquired = acquired.clone();
                std::thread::spawn(move || {
                    start.wait();
                    let permit = registry.acquire(
                        "primary".into(),
                        ModelLatencyPolicy::for_request(true, false),
                    );
                    let admitted = permit.is_ok();
                    acquired.wait();
                    drop(permit);
                    admitted
                })
            })
            .collect::<Vec<_>>();
        let admitted = handles
            .into_iter()
            .map(|handle| usize::from(handle.join().unwrap()))
            .sum::<usize>();
        assert_eq!(admitted, 1);
    }
}
