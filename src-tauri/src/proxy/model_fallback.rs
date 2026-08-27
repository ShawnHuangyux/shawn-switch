//! 模型降级规划器与错误分类。

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::ProxyError;
use serde_json::Value;

/// 该 Provider 是否允许模型级 fallback。
pub fn provider_supports_model_fallback(app_type: &AppType, provider: &Provider) -> bool {
    if !app_type.supports_local_proxy() {
        return false;
    }
    if matches!(app_type, AppType::Gemini) {
        // TODO(phase 5): Gemini 的模型位于 /models/{model}:generateContent 路径中，
        // 需先为 ProviderAdapter 增加 endpoint + body 的统一模型覆盖能力。
        return false;
    }
    !crate::proxy::providers::is_codex_official_provider(provider)
}

/// 只在有正面证据时把错误升级为模型作用域；未识别一律 false。
pub fn is_model_scoped_error(error: &ProxyError) -> bool {
    let ProxyError::UpstreamError { status, body } = error else {
        return false;
    };
    let Some(body) = body.as_deref() else {
        return false;
    };
    // 认证、权限和通用服务端错误不得因 body 偶然携带 model 字段而升级。
    if !matches!(*status, 400 | 404 | 422 | 429) {
        return false;
    }

    let parsed = serde_json::from_str::<Value>(body).ok();
    let scalar = |path: &[&str]| -> Option<String> {
        let mut value = parsed.as_ref()?;
        for key in path {
            value = value.get(*key)?;
        }
        value.as_str().map(|text| text.trim().to_ascii_lowercase())
    };
    const MODEL_CODES: &[&str] = &[
        "model_not_found",
        "model_unavailable",
        "model_disabled",
        "invalid_model",
        "unsupported_model",
        "model_not_supported",
    ];
    for path in [
        &["error", "code"][..],
        &["error", "type"][..],
        &["code"][..],
    ] {
        if scalar(path).is_some_and(|code| MODEL_CODES.contains(&code.as_str())) {
            return true;
        }
    }
    if scalar(&["error", "param"]).as_deref() == Some("model")
        || scalar(&["param"]).as_deref() == Some("model")
    {
        return true;
    }

    let model_scope = [
        &["error", "scope"][..],
        &["scope"][..],
        &["rate_limit", "scope"][..],
        &["error", "rate_limit", "scope"][..],
    ]
    .into_iter()
    .any(|path| scalar(path).as_deref() == Some("model"));
    if *status == 429 && model_scope {
        return true;
    }

    let text = body.to_ascii_lowercase();
    let explicit_model_phrase = [
        "model not found",
        "unknown model",
        "no such model",
        "model does not exist",
        "模型不存在",
        "不支持的模型",
    ]
    .iter()
    .any(|phrase| text.contains(phrase));
    matches!(*status, 400 | 404 | 429) && explicit_model_phrase
}

/// 一次失败影响的范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureScope {
    /// 换同 Provider 下一个模型。
    Model,
    /// 跳过当前 Provider 的剩余模型。
    Provider,
    /// 请求自身有误，立即停止。
    Request,
    /// 客户端已断开，立即停止。
    ClientAbort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptKind {
    Primary,
    ModelFallback,
    ProviderFallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteAttempt {
    pub provider_index: usize,
    /// None 表示让 Provider 原有映射解析首选模型。
    pub model_override: Option<String>,
    pub kind: AttemptKind,
    /// 0 为 primary，1..N 为 fallback 顺序。
    pub model_priority: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct RouteAttemptLimits {
    /// 含 primary；1 等价于关闭模型 fallback。
    pub max_model_attempts_per_provider: usize,
    pub max_provider_attempts: usize,
    /// 单次客户端请求允许的模型降级尝试总数，只统计 ModelFallback。
    pub max_model_fallback_attempts_total: usize,
}

impl Default for RouteAttemptLimits {
    fn default() -> Self {
        Self {
            max_model_attempts_per_provider: 3,
            max_provider_attempts: usize::MAX,
            max_model_fallback_attempts_total: 3,
        }
    }
}

#[derive(Debug)]
enum PlannerState {
    PrimaryPending,
    WaitingForResult,
    FallbacksPending,
    AdvanceProvider,
    Stopped,
}

/// Provider × 模型候选的懒展开状态机。
///
/// 首次尝试不带模型覆盖；只有调用方把 `AttemptFailure.outbound_model` 通过
/// `record_failure` 回喂后，planner 才按最终出站模型精确匹配候选链。
///
/// 契约：media / signature / budget 等整流器重试属于单个 RouteAttempt 内部，
/// 不调用 `record_failure`，也不消耗这里的模型或总尝试计数。
pub struct RouteAttemptPlanner<'a> {
    providers: &'a [Provider],
    app_type: &'a AppType,
    limits: RouteAttemptLimits,
    provider_index: usize,
    provider_attempts: usize,
    model_fallback_attempts: usize,
    state: PlannerState,
    fallback_models: Vec<String>,
    next_fallback_index: usize,
    last_attempt: Option<RouteAttempt>,
}

impl<'a> RouteAttemptPlanner<'a> {
    pub fn new(
        providers: &'a [Provider],
        app_type: &'a AppType,
        limits: RouteAttemptLimits,
    ) -> Self {
        Self {
            providers,
            app_type,
            limits,
            provider_index: 0,
            provider_attempts: 0,
            model_fallback_attempts: 0,
            state: PlannerState::PrimaryPending,
            fallback_models: Vec::new(),
            next_fallback_index: 0,
            last_attempt: None,
        }
    }

    /// 取下一个目标。调用方必须在失败后先调用 `record_failure`；成功后应结束计划。
    pub fn next_attempt(&mut self) -> Option<RouteAttempt> {
        loop {
            match &mut self.state {
                PlannerState::PrimaryPending => {
                    if self.provider_index >= self.providers.len()
                        || self.provider_attempts >= self.limits.max_provider_attempts
                    {
                        self.state = PlannerState::Stopped;
                        return None;
                    }
                    let attempt = RouteAttempt {
                        provider_index: self.provider_index,
                        model_override: None,
                        kind: if self.provider_index == 0 {
                            AttemptKind::Primary
                        } else {
                            AttemptKind::ProviderFallback
                        },
                        model_priority: 0,
                    };
                    self.provider_attempts += 1;
                    self.last_attempt = Some(attempt.clone());
                    self.state = PlannerState::WaitingForResult;
                    return Some(attempt);
                }
                PlannerState::FallbacksPending => {
                    if self.next_fallback_index >= self.fallback_models.len()
                        || self.model_fallback_attempts
                            >= self.limits.max_model_fallback_attempts_total
                    {
                        self.state = PlannerState::AdvanceProvider;
                        continue;
                    }
                    let model_priority = self.next_fallback_index + 1;
                    let attempt = RouteAttempt {
                        provider_index: self.provider_index,
                        model_override: Some(
                            self.fallback_models[self.next_fallback_index].clone(),
                        ),
                        kind: AttemptKind::ModelFallback,
                        model_priority,
                    };
                    self.next_fallback_index += 1;
                    self.model_fallback_attempts += 1;
                    self.last_attempt = Some(attempt.clone());
                    self.state = PlannerState::WaitingForResult;
                    return Some(attempt);
                }
                PlannerState::AdvanceProvider => {
                    self.provider_index = self.provider_index.saturating_add(1);
                    self.state = PlannerState::PrimaryPending;
                }
                PlannerState::WaitingForResult | PlannerState::Stopped => return None,
            }
        }
    }

    /// 当前 Provider 是否能为给定的最终出站模型产出至少一个模型 fallback。
    pub fn can_fallback_model(&self, resolved_outbound_model: Option<&str>) -> bool {
        self.fallbacks_for_current_provider(resolved_outbound_model)
            .is_some_and(|models| !models.is_empty())
    }

    /// 本次规划的目标未真正发出（如熔断器拒绝）：回滚计数并跳到下一个 Provider。
    pub fn discard_current_attempt(&mut self) {
        if !matches!(self.state, PlannerState::WaitingForResult) {
            return;
        }
        let Some(attempt) = self.last_attempt.take() else {
            return;
        };
        match attempt.kind {
            AttemptKind::Primary | AttemptKind::ProviderFallback => {
                self.provider_attempts = self.provider_attempts.saturating_sub(1);
            }
            AttemptKind::ModelFallback => {
                self.model_fallback_attempts = self.model_fallback_attempts.saturating_sub(1);
            }
        }
        self.state = PlannerState::AdvanceProvider;
    }

    /// 回喂上一次尝试的失败结果。模型解析前失败或链未命中时失败安全地换 Provider。
    pub fn record_failure(&mut self, scope: FailureScope, resolved_outbound_model: Option<&str>) {
        if !matches!(self.state, PlannerState::WaitingForResult) {
            return;
        }

        match scope {
            FailureScope::Request | FailureScope::ClientAbort => {
                self.state = PlannerState::Stopped;
            }
            FailureScope::Provider => {
                self.state = PlannerState::AdvanceProvider;
            }
            FailureScope::Model => {
                let Some(last_attempt) = self.last_attempt.as_ref() else {
                    self.state = PlannerState::Stopped;
                    return;
                };

                if last_attempt.kind == AttemptKind::ModelFallback {
                    self.state = if self.next_fallback_index < self.fallback_models.len() {
                        PlannerState::FallbacksPending
                    } else {
                        PlannerState::AdvanceProvider
                    };
                    return;
                }

                if let Some(models) = self.fallbacks_for_current_provider(resolved_outbound_model) {
                    self.fallback_models = models;
                    self.next_fallback_index = 0;
                    self.state = PlannerState::FallbacksPending;
                } else {
                    self.state = PlannerState::AdvanceProvider;
                }
            }
        }
    }

    fn fallbacks_for_current_provider(
        &self,
        resolved_outbound_model: Option<&str>,
    ) -> Option<Vec<String>> {
        let model = resolved_outbound_model?.trim();
        if model.is_empty() || self.limits.max_model_attempts_per_provider <= 1 {
            return None;
        }
        let provider = self.providers.get(self.provider_index)?;
        if !provider_supports_model_fallback(self.app_type, provider) {
            return None;
        }
        let policy = provider.meta.as_ref()?.model_fallback.as_ref()?;
        if !policy.is_effective() || policy.validate().is_err() {
            return None;
        }
        let chain = policy.chain_for(model)?;
        let max_fallbacks = self
            .limits
            .max_model_attempts_per_provider
            .saturating_sub(1);
        let models = chain
            .fallback_models
            .iter()
            .take(max_fallbacks)
            .map(|candidate| candidate.trim().to_string())
            .collect::<Vec<_>>();
        (!models.is_empty()).then_some(models)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_model_scoped_error, provider_supports_model_fallback, AttemptKind, FailureScope,
        RouteAttemptLimits, RouteAttemptPlanner,
    };
    use crate::app_config::AppType;
    use crate::provider::{ModelFallbackChain, ModelFallbackPolicy, Provider, ProviderMeta};
    use serde_json::json;

    fn provider(id: &str, policy: Option<ModelFallbackPolicy>) -> Provider {
        let mut provider = Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({ "env": { "ANTHROPIC_BASE_URL": "https://example.com" } }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            model_fallback: policy,
            ..ProviderMeta::default()
        });
        provider
    }

    fn policy(primary: &str, fallbacks: &[&str]) -> ModelFallbackPolicy {
        ModelFallbackPolicy {
            enabled: true,
            chains: vec![ModelFallbackChain {
                primary_model: primary.to_string(),
                fallback_models: fallbacks.iter().map(|model| (*model).to_string()).collect(),
            }],
        }
    }

    fn limits() -> RouteAttemptLimits {
        RouteAttemptLimits {
            max_model_attempts_per_provider: 3,
            max_provider_attempts: 3,
            max_model_fallback_attempts_total: 3,
        }
    }

    #[test]
    fn capability_rejects_unsupported_and_official_routes() {
        let third_party = provider("third-party", Some(policy("m1", &["m2"])));
        assert!(provider_supports_model_fallback(
            &AppType::Claude,
            &third_party
        ));
        assert!(provider_supports_model_fallback(
            &AppType::Codex,
            &third_party
        ));
        assert!(!provider_supports_model_fallback(
            &AppType::Gemini,
            &third_party
        ));
        assert!(!provider_supports_model_fallback(
            &AppType::OpenCode,
            &third_party
        ));
        assert!(!provider_supports_model_fallback(
            &AppType::Pi,
            &third_party
        ));

        let mut official = provider("official", Some(policy("m1", &["m2"])));
        official.id = crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string();
        official.category = Some("official".to_string());
        assert!(!provider_supports_model_fallback(
            &AppType::Codex,
            &official
        ));
    }

    #[test]
    fn no_policy_preserves_provider_loop_order() {
        let providers = vec![
            provider("p1", None),
            provider("p2", None),
            provider("p3", None),
        ];
        let mut planner = RouteAttemptPlanner::new(&providers, &AppType::Claude, limits());

        let first = planner.next_attempt().unwrap();
        assert_eq!(
            (first.provider_index, first.kind, first.model_override),
            (0, AttemptKind::Primary, None)
        );
        planner.record_failure(FailureScope::Model, Some("m1"));
        let second = planner.next_attempt().unwrap();
        assert_eq!(
            (second.provider_index, second.kind, second.model_override),
            (1, AttemptKind::ProviderFallback, None)
        );
        planner.record_failure(FailureScope::Model, Some("m1"));
        let third = planner.next_attempt().unwrap();
        assert_eq!(
            (third.provider_index, third.kind, third.model_override),
            (2, AttemptKind::ProviderFallback, None)
        );
        planner.record_failure(FailureScope::Model, Some("m1"));
        assert!(planner.next_attempt().is_none());
    }

    #[test]
    fn model_failures_walk_chain_then_next_provider() {
        let providers = vec![
            provider("p1", Some(policy("m1", &["m2", "m3"]))),
            provider("p2", Some(policy("n1", &["n2"]))),
        ];
        let mut planner = RouteAttemptPlanner::new(&providers, &AppType::Claude, limits());

        assert_eq!(planner.next_attempt().unwrap().kind, AttemptKind::Primary);
        planner.record_failure(FailureScope::Model, Some("m1"));
        let m2 = planner.next_attempt().unwrap();
        assert_eq!(
            (
                m2.provider_index,
                m2.model_override.as_deref(),
                m2.model_priority
            ),
            (0, Some("m2"), 1)
        );
        planner.record_failure(FailureScope::Model, Some("m2"));
        let m3 = planner.next_attempt().unwrap();
        assert_eq!(
            (
                m3.provider_index,
                m3.model_override.as_deref(),
                m3.model_priority
            ),
            (0, Some("m3"), 2)
        );
        planner.record_failure(FailureScope::Model, Some("m3"));
        let p2 = planner.next_attempt().unwrap();
        assert_eq!(
            (p2.provider_index, p2.kind, p2.model_override),
            (1, AttemptKind::ProviderFallback, None)
        );
    }

    #[test]
    fn provider_failure_skips_remaining_models() {
        let providers = vec![
            provider("p1", Some(policy("m1", &["m2", "m3"]))),
            provider("p2", None),
        ];
        let mut planner = RouteAttemptPlanner::new(&providers, &AppType::Claude, limits());
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Provider, Some("m1"));
        let next = planner.next_attempt().unwrap();
        assert_eq!(
            (next.provider_index, next.kind, next.model_override),
            (1, AttemptKind::ProviderFallback, None)
        );
    }

    #[test]
    fn request_and_client_abort_stop_permanently() {
        for scope in [FailureScope::Request, FailureScope::ClientAbort] {
            let providers = vec![
                provider("p1", Some(policy("m1", &["m2"]))),
                provider("p2", None),
            ];
            let mut planner = RouteAttemptPlanner::new(&providers, &AppType::Claude, limits());
            planner.next_attempt().unwrap();
            planner.record_failure(scope, Some("m1"));
            assert!(planner.next_attempt().is_none());
            assert!(planner.next_attempt().is_none());
        }
    }

    #[test]
    fn missing_or_unknown_resolved_model_fails_safe_to_next_provider() {
        for resolved in [None, Some("unknown-model")] {
            let providers = vec![
                provider("p1", Some(policy("m1", &["m2"]))),
                provider("p2", None),
            ];
            let mut planner = RouteAttemptPlanner::new(&providers, &AppType::Claude, limits());
            planner.next_attempt().unwrap();
            planner.record_failure(FailureScope::Model, resolved);
            assert_eq!(planner.next_attempt().unwrap().provider_index, 1);
        }
    }

    #[test]
    fn one_model_attempt_disables_model_fallback() {
        let providers = vec![
            provider("p1", Some(policy("m1", &["m2"]))),
            provider("p2", None),
        ];
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            RouteAttemptLimits {
                max_model_attempts_per_provider: 1,
                ..limits()
            },
        );
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Model, Some("m1"));
        assert_eq!(planner.next_attempt().unwrap().provider_index, 1);
    }

    #[test]
    fn default_limits_do_not_truncate_provider_only_queues() {
        let providers = (0..7)
            .map(|index| provider(&format!("p{index}"), None))
            .collect::<Vec<_>>();
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, RouteAttemptLimits::default());
        let mut count = 0;
        while planner.next_attempt().is_some() {
            count += 1;
            planner.record_failure(FailureScope::Model, Some("m1"));
        }
        assert_eq!(count, 7);
    }

    #[test]
    fn model_fallback_limit_does_not_truncate_provider_queue() {
        let providers = (0..5)
            .map(|index| {
                provider(
                    &format!("p{index}"),
                    Some(policy("m1", &["m2", "m3", "m4", "m5"])),
                )
            })
            .collect::<Vec<_>>();
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            RouteAttemptLimits {
                max_model_attempts_per_provider: 5,
                max_provider_attempts: 5,
                max_model_fallback_attempts_total: 3,
            },
        );
        let mut provider_attempts = 0;
        let mut model_fallback_attempts = 0;
        while let Some(attempt) = planner.next_attempt() {
            match attempt.kind {
                AttemptKind::Primary | AttemptKind::ProviderFallback => provider_attempts += 1,
                AttemptKind::ModelFallback => model_fallback_attempts += 1,
            }
            let resolved = attempt.model_override.as_deref().unwrap_or("m1");
            planner.record_failure(FailureScope::Model, Some(resolved));
        }
        assert_eq!(model_fallback_attempts, 3);
        assert_eq!(provider_attempts, 5);
    }

    #[test]
    fn discarded_provider_attempt_rolls_back_budget_and_reaches_third_provider() {
        let providers = vec![
            provider("p1", None),
            provider("p2", None),
            provider("p3", None),
        ];
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            RouteAttemptLimits {
                max_model_attempts_per_provider: 3,
                max_provider_attempts: 2,
                max_model_fallback_attempts_total: 3,
            },
        );

        assert_eq!(planner.next_attempt().unwrap().provider_index, 0);
        planner.record_failure(FailureScope::Provider, None);
        assert_eq!(planner.next_attempt().unwrap().provider_index, 1);
        planner.discard_current_attempt();
        assert_eq!(planner.next_attempt().unwrap().provider_index, 2);
    }

    #[test]
    fn classifier_requires_positive_model_evidence() {
        for code in [
            "model_not_found",
            "model_unavailable",
            "model_disabled",
            "invalid_model",
            "unsupported_model",
            "model_not_supported",
        ] {
            assert!(is_model_scoped_error(
                &crate::proxy::ProxyError::UpstreamError {
                    status: 400,
                    body: Some(format!(r#"{{"error":{{"code":"{code}"}}}}"#)),
                }
            ));
        }
        assert!(is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 422,
                body: Some(r#"{"error":{"param":"model"}}"#.to_string()),
            }
        ));
        assert!(is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 429,
                body: Some(r#"{"rate_limit":{"scope":"model"}}"#.to_string()),
            }
        ));
        assert!(is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 404,
                body: Some("unknown model xyz".to_string()),
            }
        ));
        for status in [401, 403, 500] {
            assert!(!is_model_scoped_error(
                &crate::proxy::ProxyError::UpstreamError {
                    status,
                    body: Some(
                        r#"{"error":{"code":"model_not_found","param":"model"}}"#.to_string()
                    ),
                }
            ));
        }
    }

    #[test]
    fn classifier_rejects_ambiguous_and_non_http_failures() {
        for error in [
            crate::proxy::ProxyError::UpstreamError {
                status: 400,
                body: Some(
                    r#"{"error":{"message":"invalid request body for model field"}}"#.to_string(),
                ),
            },
            crate::proxy::ProxyError::UpstreamError {
                status: 422,
                body: Some("model not found".to_string()),
            },
            crate::proxy::ProxyError::UpstreamError {
                status: 401,
                body: Some("model not found".to_string()),
            },
            crate::proxy::ProxyError::Timeout("first byte timeout".to_string()),
            crate::proxy::ProxyError::ForwardFailed("dns connect failed".to_string()),
            crate::proxy::ProxyError::AuthError("forbidden".to_string()),
        ] {
            assert!(
                !is_model_scoped_error(&error),
                "unexpected model scope: {error}"
            );
        }
    }

    #[test]
    fn mapped_outbound_model_selects_chain_not_client_alias() {
        let provider = provider("p1", Some(policy("gpt-5.6-sol", &["glm-5.2"])));
        let providers = vec![provider];
        let mut planner = RouteAttemptPlanner::new(&providers, &AppType::Claude, limits());
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Model, Some("gpt-5.6-sol"));
        assert_eq!(
            planner.next_attempt().unwrap().model_override.as_deref(),
            Some("glm-5.2")
        );
    }
}
