//! 模型降级规划器与错误分类。

use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::{ModelFallbackPolicy, Provider};
use crate::proxy::circuit_breaker::{AllowResult, CircuitBreaker, CircuitBreakerConfig};
use crate::proxy::ProxyError;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// 模型级熔断器注册表，与 ProviderRouter 的 provider 熔断状态完全隔离。
pub struct ModelBreakerRegistry {
    db: Arc<Database>,
    breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    config: CircuitBreakerConfig,
}

impl ModelBreakerRegistry {
    pub fn new(db: Arc<Database>) -> Self {
        use std::sync::{LazyLock, Mutex, Weak};
        type Breakers = RwLock<HashMap<String, Arc<CircuitBreaker>>>;
        static REGISTRIES: LazyLock<Mutex<HashMap<usize, Weak<Breakers>>>> =
            LazyLock::new(|| Mutex::new(HashMap::new()));
        let database_key = Arc::as_ptr(&db) as usize;
        let breakers = {
            let mut registries = REGISTRIES
                .lock()
                .expect("model breaker registry lock poisoned");
            registries.retain(|_, registry| registry.strong_count() > 0);
            registries
                .get(&database_key)
                .and_then(Weak::upgrade)
                .unwrap_or_else(|| {
                    let registry = Arc::new(RwLock::new(HashMap::new()));
                    registries.insert(database_key, Arc::downgrade(&registry));
                    registry
                })
        };
        Self {
            db,
            breakers,
            config: CircuitBreakerConfig::default(),
        }
    }

    #[cfg(test)]
    fn with_config(db: Arc<Database>, config: CircuitBreakerConfig) -> Self {
        Self {
            db,
            breakers: Arc::new(RwLock::new(HashMap::new())),
            config,
        }
    }

    fn key(provider_id: &str, app_type: &str, model_id: &str) -> String {
        format!("{app_type}\0{provider_id}\0{model_id}")
    }

    async fn breaker(
        &self,
        provider_id: &str,
        app_type: &str,
        model_id: &str,
    ) -> Arc<CircuitBreaker> {
        let key = Self::key(provider_id, app_type, model_id);
        if let Some(breaker) = self.breakers.read().await.get(&key).cloned() {
            return breaker;
        }
        // 首次见到这个 (provider, app, model) 时从持久化健康度重建熔断状态，
        // 让重启后的第一批请求不必把已知打死的模型重新撞一遍。
        let restored = self.restore_breaker(provider_id, app_type, model_id).await;
        let mut breakers = self.breakers.write().await;
        breakers.entry(key).or_insert(restored).clone()
    }

    async fn restore_breaker(
        &self,
        provider_id: &str,
        app_type: &str,
        model_id: &str,
    ) -> Arc<CircuitBreaker> {
        let Ok(health) = self
            .db
            .get_model_route_health(provider_id, app_type, model_id)
            .await
        else {
            return Arc::new(CircuitBreaker::new(self.config.clone()));
        };
        let since_last_failure = health.last_failure_at.as_deref().and_then(|timestamp| {
            let parsed = chrono::DateTime::parse_from_rfc3339(timestamp).ok()?;
            (chrono::Utc::now() - parsed.with_timezone(&chrono::Utc))
                .to_std()
                .ok()
        });
        Arc::new(
            CircuitBreaker::restored(
                self.config.clone(),
                health.consecutive_failures,
                since_last_failure,
            )
            .await,
        )
    }

    pub async fn allow(&self, provider_id: &str, app_type: &str, model_id: &str) -> AllowResult {
        self.breaker(provider_id, app_type, model_id)
            .await
            .allow_request()
            .await
    }

    pub async fn reset(&self, provider_id: &str, app_type: &str, model_id: &str) {
        let key = Self::key(provider_id, app_type, model_id);
        if let Some(breaker) = self.breakers.write().await.remove(&key) {
            breaker.reset().await;
        }
    }

    pub async fn record_success(
        &self,
        provider_id: &str,
        app_type: &str,
        model_id: &str,
        used_half_open_permit: bool,
    ) {
        self.breaker(provider_id, app_type, model_id)
            .await
            .record_success(used_half_open_permit)
            .await;
        if let Err(error) = self
            .db
            .update_model_route_health_with_threshold(
                provider_id,
                app_type,
                model_id,
                true,
                None,
                self.config.failure_threshold,
            )
            .await
        {
            log::warn!("[{app_type}] 记录模型成功健康状态失败: provider={provider_id}, model={model_id}, error={error}");
        }
    }

    pub async fn record_failure(
        &self,
        provider_id: &str,
        app_type: &str,
        model_id: &str,
        used_half_open_permit: bool,
        error: &str,
    ) {
        self.breaker(provider_id, app_type, model_id)
            .await
            .record_failure(used_half_open_permit)
            .await;
        if let Err(db_error) = self
            .db
            .update_model_route_health_with_threshold(
                provider_id,
                app_type,
                model_id,
                false,
                Some(error.to_string()),
                self.config.failure_threshold,
            )
            .await
        {
            log::warn!("[{app_type}] 记录模型失败健康状态失败: provider={provider_id}, model={model_id}, error={db_error}");
        }
    }

    pub async fn release_neutral(
        &self,
        provider_id: &str,
        app_type: &str,
        model_id: &str,
        used_half_open_permit: bool,
    ) {
        if used_half_open_permit {
            self.breaker(provider_id, app_type, model_id)
                .await
                .release_half_open_permit();
        }
    }

    #[cfg(test)]
    async fn state(
        &self,
        provider_id: &str,
        app_type: &str,
        model_id: &str,
    ) -> Option<crate::proxy::circuit_breaker::CircuitState> {
        let key = Self::key(provider_id, app_type, model_id);
        let breaker = self.breakers.read().await.get(&key).cloned()?;
        Some(breaker.get_state().await)
    }
}

/// 该 Provider 是否允许模型级 fallback。
pub fn provider_supports_model_fallback(app_type: &AppType, provider: &Provider) -> bool {
    // Desktop uses this gateway without CLI live takeover. Keep its request
    // capability separate from supports_local_proxy's takeover capability.
    if !app_type.supports_local_proxy()
        && !matches!(app_type, AppType::ClaudeDesktop | AppType::Hermes)
    {
        return false;
    }
    if matches!(app_type, AppType::Gemini) {
        // TODO(phase 5): Gemini 的模型位于 /models/{model}:generateContent 路径中，
        // 需先为 ProviderAdapter 增加 endpoint + body 的统一模型覆盖能力。
        return false;
    }
    // 降级链本身是 app 级全局配置，Provider 侧只保留"是否参与"这一个开关。
    if !provider
        .meta
        .as_ref()
        .and_then(|meta| meta.model_fallback_enabled)
        .unwrap_or(false)
    {
        return false;
    }
    !crate::proxy::providers::is_codex_official_provider(provider)
}

/// Allowlisted structured evidence, safe to summarize as a typed rejection.
pub(crate) fn has_structured_model_error(error: &ProxyError) -> bool {
    let ProxyError::UpstreamError { status, body } = error else {
        return false;
    };
    let Some(body) = body.as_deref() else {
        return false;
    };
    // 认证失败换模型无效，且必须优先于任何结构化模型证据。
    if matches!(*status, 401 | 403) {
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
    *status == 429 && model_scope
}

/// Preserve free-text compatibility for routing decisions. Workspace diagnostics
/// use only the structured classifier above.
pub fn is_model_scoped_error(error: &ProxyError) -> bool {
    if has_structured_model_error(error) {
        return true;
    }
    let ProxyError::UpstreamError {
        status: 400 | 404 | 429,
        body: Some(body),
    } = error
    else {
        return false;
    };
    let text = body.to_ascii_lowercase();
    [
        "model not found",
        "unknown model",
        "no such model",
        "model does not exist",
        "模型不存在",
        "不支持的模型",
    ]
    .iter()
    .any(|phrase| text.contains(phrase))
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
    /// 单个阶梯档位最多扫描多少个 Provider。由 `max_retries + 1` 派生。
    pub max_provider_sweep_width: usize,
    /// primary 之下最多下探几档模型；0 等价于关闭模型降级。
    pub max_ladder_depth: usize,
    /// 单次客户端请求的尝试总数硬上限（含 primary 档）。
    pub max_total_attempts: usize,
    /// 全局挂钟预算。模型主序下最坏情况是 档位数 × 供应商数 次尝试，
    /// 仅靠次数封顶不够——客户端会先超时。`None` 表示不限制。
    pub total_budget: Option<std::time::Duration>,
}

impl Default for RouteAttemptLimits {
    fn default() -> Self {
        Self {
            max_provider_sweep_width: usize::MAX,
            max_ladder_depth: 2,
            max_total_attempts: 9,
            total_budget: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteStop {
    Exhausted,
    Budget,
    AttemptCap,
    ScanLimit,
    DepthLimit,
    AllDeferred,
    RequestStopped,
    Unknown,
}

#[derive(Debug)]
enum PlannerState {
    /// 待发出当前 (档位, Provider) 组合。
    Pending,
    WaitingForResult,
    /// 同档位换下一个 Provider。
    AdvanceProvider,
    /// 当前档位的 Provider 扫描已结束，尝试下探一档。
    DescendTier,
    Stopped(RouteStop),
}

/// 模型主序（广度优先）的懒展开状态机。
///
/// 外层游标是模型阶梯档位，内层游标是 Provider：先把**同一个模型**在所有
/// Provider 上试一遍，全部失败才下探到阶梯的下一档模型并复位 Provider 游标。
/// 面向多供应商用户——他们不缺供应商，缺的是那个模型，所以跨供应商保住模型
/// 质量优先于供应商亲和性。
///
/// 档位 0 是 primary：不带模型覆盖，由各 Provider 用自己的映射解析出站模型
/// （即原有的 Provider 故障转移循环）。档位 1..N 才把阶梯里的模型显式覆盖到
/// 每个 Provider 上。阶梯本身在首次拿到模型级失败时按出站模型解析一次。
///
/// 契约：media / signature / budget 等整流器重试属于单个 RouteAttempt 内部，
/// 不调用 `record_failure`，也不消耗这里的任何计数。
pub struct RouteAttemptPlanner<'a> {
    providers: &'a [Provider],
    app_type: &'a AppType,
    ladder_source: &'a ModelFallbackPolicy,
    limits: RouteAttemptLimits,
    started_at: std::time::Instant,
    /// 档位 1..N 的模型，首次模型级失败时按出站模型解析。
    ladder: Vec<String>,
    ladder_resolved: bool,
    /// 解析出阶梯的那个 primary 出站模型，用于向用户说明"从什么降到了什么"。
    ladder_primary: Option<String>,
    /// 0 = primary 档。
    tier: usize,
    provider_index: usize,
    /// 当前档位已真正发出的尝试数。
    sweep_count: usize,
    total_attempts: usize,
    /// 当前档位是否见过模型级失败。纯 Provider 故障不该触发降级——
    /// 换个更差的模型救不了挂掉的上游，只会放大重复计费。
    tier_saw_model_failure: bool,
    scan_truncated: bool,
    discarded_any: bool,
    state: PlannerState,
    last_attempt: Option<RouteAttempt>,
}

impl<'a> RouteAttemptPlanner<'a> {
    pub fn new(
        providers: &'a [Provider],
        app_type: &'a AppType,
        ladder_source: &'a ModelFallbackPolicy,
        limits: RouteAttemptLimits,
    ) -> Self {
        Self {
            providers,
            app_type,
            ladder_source,
            limits,
            started_at: std::time::Instant::now(),
            ladder: Vec::new(),
            ladder_resolved: false,
            ladder_primary: None,
            tier: 0,
            provider_index: 0,
            sweep_count: 0,
            total_attempts: 0,
            tier_saw_model_failure: false,
            scan_truncated: false,
            discarded_any: false,
            state: PlannerState::Pending,
            last_attempt: None,
        }
    }

    fn budget_exhausted(&self) -> bool {
        self.limits
            .total_budget
            .is_some_and(|budget| self.started_at.elapsed() >= budget)
    }

    pub fn remaining_budget(&self) -> Option<std::time::Duration> {
        self.limits
            .total_budget
            .map(|budget| budget.saturating_sub(self.started_at.elapsed()))
    }

    /// 取下一个目标。调用方必须在失败后先调用 `record_failure`；成功后应结束计划。
    pub fn next_attempt(&mut self) -> Option<RouteAttempt> {
        loop {
            match &mut self.state {
                PlannerState::Pending => {
                    if self.budget_exhausted() {
                        self.state = PlannerState::Stopped(RouteStop::Budget);
                        return None;
                    }
                    if self.provider_index >= self.providers.len() {
                        self.state = PlannerState::DescendTier;
                        continue;
                    }
                    // 降级档位需要 Provider 支持模型覆盖；不支持的直接跳过，
                    // 不占用本档的扫描宽度。primary 档不受此限制。
                    if self.tier > 0
                        && !provider_supports_model_fallback(
                            self.app_type,
                            &self.providers[self.provider_index],
                        )
                    {
                        self.provider_index = self.provider_index.saturating_add(1);
                        continue;
                    }
                    if self.sweep_count >= self.limits.max_provider_sweep_width {
                        self.scan_truncated = true;
                        self.state = PlannerState::DescendTier;
                        continue;
                    }
                    if self.total_attempts >= self.limits.max_total_attempts {
                        self.state = PlannerState::Stopped(RouteStop::AttemptCap);
                        return None;
                    }
                    let attempt = RouteAttempt {
                        provider_index: self.provider_index,
                        model_override: if self.tier == 0 {
                            None
                        } else {
                            Some(self.ladder[self.tier - 1].clone())
                        },
                        kind: if self.tier > 0 {
                            AttemptKind::ModelFallback
                        } else if self.provider_index == 0 {
                            AttemptKind::Primary
                        } else {
                            AttemptKind::ProviderFallback
                        },
                        model_priority: self.tier,
                    };
                    self.sweep_count += 1;
                    self.total_attempts += 1;
                    self.last_attempt = Some(attempt.clone());
                    self.state = PlannerState::WaitingForResult;
                    return Some(attempt);
                }
                PlannerState::AdvanceProvider => {
                    self.provider_index = self.provider_index.saturating_add(1);
                    self.state = PlannerState::Pending;
                }
                PlannerState::DescendTier => {
                    // 本档只碰到 Provider 级故障时不下探：换更差的模型救不了挂掉的
                    // 上游，只会多付一份重复计费。
                    if !self.tier_saw_model_failure
                        || self.tier >= self.limits.max_ladder_depth
                        || !self.ladder_resolved
                        || self.tier >= self.ladder.len()
                    {
                        self.state = PlannerState::Stopped(self.exhaustion_reason());
                        return None;
                    }
                    self.tier += 1;
                    self.provider_index = 0;
                    self.sweep_count = 0;
                    self.tier_saw_model_failure = false;
                    self.state = PlannerState::Pending;
                }
                PlannerState::WaitingForResult | PlannerState::Stopped(_) => return None,
            }
        }
    }

    /// Only a terminal planner has a stop reason. A pending result also makes
    /// next_attempt return None, but does not mean the search has finished.
    pub fn stop_reason(&self) -> Option<RouteStop> {
        match self.state {
            PlannerState::Stopped(reason) => Some(reason),
            _ => None,
        }
    }

    fn exhaustion_reason(&self) -> RouteStop {
        if self.scan_truncated {
            RouteStop::ScanLimit
        } else if self.tier_saw_model_failure
            && self.tier >= self.limits.max_ladder_depth
            && self.tier < self.ladder.len()
        {
            RouteStop::DepthLimit
        } else if self.discarded_any && self.total_attempts == 0 {
            RouteStop::AllDeferred
        } else {
            RouteStop::Exhausted
        }
    }

    /// 解析出当前阶梯的那个 primary 出站模型。
    pub fn ladder_primary(&self) -> Option<&str> {
        self.ladder_primary
            .as_deref()
            .filter(|_| self.limits.max_ladder_depth > 0)
    }

    /// 本次规划的目标未真正发出（如熔断器拒绝）：回滚计数并跳到同档的下一个 Provider。
    ///
    /// 模型主序下相邻尝试落在不同 Provider 上，Provider 熔断与模型熔断的拒绝
    /// 处理因此收敛为同一件事——都只是"这个 (档位, Provider) 格子不可用"。
    pub fn discard_current_attempt(&mut self) {
        if !matches!(self.state, PlannerState::WaitingForResult) {
            return;
        }
        if self.last_attempt.take().is_none() {
            return;
        }
        self.discarded_any = true;
        self.sweep_count = self.sweep_count.saturating_sub(1);
        self.total_attempts = self.total_attempts.saturating_sub(1);
        self.state = PlannerState::AdvanceProvider;
    }

    /// 熔断拒绝是已知的模型不可用证据，允许扫描后继续下探；
    /// 尚未发出上游请求，不消耗预算，也不重复增加健康度失败计数。
    pub fn discard_current_model_attempt(&mut self, resolved_outbound_model: Option<&str>) {
        if !matches!(self.state, PlannerState::WaitingForResult) || self.last_attempt.is_none() {
            return;
        }
        self.record_failure(FailureScope::Model, resolved_outbound_model);
        self.last_attempt = None;
        self.discarded_any = true;
        self.sweep_count = self.sweep_count.saturating_sub(1);
        self.total_attempts = self.total_attempts.saturating_sub(1);
    }

    /// 回喂上一次尝试的失败结果。
    ///
    /// 模型级失败只说明"这一家的这个模型不行"，不代表别家也不行——所以先换
    /// 同档的下一个 Provider，整档扫完才下探阶梯。
    pub fn record_failure(&mut self, scope: FailureScope, resolved_outbound_model: Option<&str>) {
        if !matches!(self.state, PlannerState::WaitingForResult) {
            return;
        }

        match scope {
            FailureScope::Request | FailureScope::ClientAbort => {
                self.state = PlannerState::Stopped(RouteStop::RequestStopped);
            }
            FailureScope::Provider => {
                self.state = PlannerState::AdvanceProvider;
            }
            FailureScope::Model => {
                if self.last_attempt.is_none() {
                    self.state = PlannerState::Stopped(RouteStop::Unknown);
                    return;
                }
                self.tier_saw_model_failure = true;
                // 阶梯按首次观察到的出站模型解析一次，之后对所有 Provider 生效。
                if !self.ladder_resolved {
                    if let Some(models) = self.ladder_for(resolved_outbound_model) {
                        self.ladder = models;
                        self.ladder_resolved = true;
                        self.ladder_primary = resolved_outbound_model
                            .map(|model| model.trim().to_string())
                            .filter(|model| !model.is_empty());
                    }
                }
                self.state = PlannerState::AdvanceProvider;
            }
        }
    }

    /// 从 app 级全局阶梯按最终出站模型解析降级候选。
    fn ladder_for(&self, resolved_outbound_model: Option<&str>) -> Option<Vec<String>> {
        let model = resolved_outbound_model?.trim();
        if model.is_empty() {
            return None;
        }
        if !self.ladder_source.is_effective() || self.ladder_source.validate().is_err() {
            return None;
        }
        let chain = self.ladder_source.chain_for(model)?;
        let models = chain
            .fallback_models
            .iter()
            .map(|candidate| candidate.trim().to_string())
            .collect::<Vec<_>>();
        (!models.is_empty()).then_some(models)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_model_scoped_error, provider_supports_model_fallback, AttemptKind, FailureScope,
        ModelBreakerRegistry, RouteAttemptLimits, RouteAttemptPlanner,
    };
    use crate::app_config::AppType;
    use crate::database::Database;
    use crate::provider::{ModelFallbackChain, ModelFallbackPolicy, Provider, ProviderMeta};
    use crate::proxy::circuit_breaker::{CircuitBreakerConfig, CircuitState};
    use serde_json::json;
    use std::sync::Arc;

    /// `joins` = 该 Provider 是否参与模型降级（阶梯本身是全局的）。
    fn provider(id: &str, joins: bool) -> Provider {
        let mut provider = Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({ "env": { "ANTHROPIC_BASE_URL": "https://example.com" } }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            model_fallback_enabled: Some(joins),
            ..ProviderMeta::default()
        });
        provider
    }

    fn ladder(primary: &str, fallbacks: &[&str]) -> ModelFallbackPolicy {
        ModelFallbackPolicy {
            enabled: true,
            chains: vec![ModelFallbackChain {
                primary_model: primary.to_string(),
                fallback_models: fallbacks.iter().map(|model| (*model).to_string()).collect(),
            }],
        }
    }

    fn no_ladder() -> ModelFallbackPolicy {
        ModelFallbackPolicy::default()
    }

    fn limits() -> RouteAttemptLimits {
        RouteAttemptLimits {
            max_provider_sweep_width: 3,
            max_ladder_depth: 2,
            max_total_attempts: 9,
            total_budget: None,
        }
    }

    /// (provider_index, model_override, kind) 三元组，便于断言整条扫描轨迹。
    fn trace(planner: &mut RouteAttemptPlanner<'_>) -> Vec<(usize, Option<String>, AttemptKind)> {
        let mut steps = Vec::new();
        while let Some(attempt) = planner.next_attempt() {
            let resolved = attempt
                .model_override
                .clone()
                .unwrap_or_else(|| "m1".to_string());
            steps.push((
                attempt.provider_index,
                attempt.model_override.clone(),
                attempt.kind,
            ));
            planner.record_failure(FailureScope::Model, Some(&resolved));
        }
        steps
    }

    #[test]
    fn terminal_causes_distinguish_exhaustion_from_truncated_search() {
        use super::RouteStop::*;
        let providers = [provider("p1", true), provider("p2", true)];
        let chain = ladder("m1", &["m2", "m3"]);
        for (configured_limits, reason, issued) in [
            (limits(), Exhausted, 6),
            (
                RouteAttemptLimits {
                    max_total_attempts: 6,
                    ..limits()
                },
                Exhausted,
                6,
            ),
            (
                RouteAttemptLimits {
                    max_total_attempts: 1,
                    ..limits()
                },
                AttemptCap,
                1,
            ),
            (
                RouteAttemptLimits {
                    max_provider_sweep_width: 1,
                    ..limits()
                },
                ScanLimit,
                3,
            ),
            (
                RouteAttemptLimits {
                    max_ladder_depth: 1,
                    ..limits()
                },
                DepthLimit,
                4,
            ),
            (
                RouteAttemptLimits {
                    max_ladder_depth: 0,
                    ..limits()
                },
                DepthLimit,
                2,
            ),
            (
                RouteAttemptLimits {
                    total_budget: Some(std::time::Duration::ZERO),
                    ..limits()
                },
                Budget,
                0,
            ),
        ] {
            let mut planner =
                RouteAttemptPlanner::new(&providers, &AppType::Claude, &chain, configured_limits);
            assert_eq!(planner.stop_reason(), None);
            assert_eq!(trace(&mut planner).len(), issued);
            assert_eq!(planner.stop_reason(), Some(reason));
            assert!(planner.next_attempt().is_none());
            assert_eq!(planner.stop_reason(), Some(reason));
        }
    }

    #[test]
    fn all_deferred_requires_discarded_attempts_and_no_sent_attempts() {
        use super::RouteStop::*;
        let chain = ladder("m1", &["m2"]);
        let providers = [provider("p1", true)];
        for (failure, expected) in [
            (None, AllDeferred),
            (Some(FailureScope::Request), RequestStopped),
            (Some(FailureScope::Provider), Exhausted),
        ] {
            let mut planner =
                RouteAttemptPlanner::new(&providers, &AppType::Claude, &chain, limits());
            planner.next_attempt().unwrap();
            assert!(planner.next_attempt().is_none());
            assert_eq!(planner.stop_reason(), None);
            planner.discard_current_model_attempt(Some("m1"));
            planner.next_attempt().unwrap();
            if let Some(scope) = failure {
                planner.record_failure(scope, Some("m2"));
            } else {
                planner.discard_current_attempt();
            }
            assert!(planner.next_attempt().is_none());
            assert_eq!(planner.stop_reason(), Some(expected));
        }
    }

    #[test]
    fn hermes_gateway_supports_opted_in_model_fallback() {
        assert!(provider_supports_model_fallback(
            &AppType::Hermes,
            &provider("hermes", true)
        ));
        assert!(!provider_supports_model_fallback(
            &AppType::Hermes,
            &provider("hermes", false)
        ));
    }

    #[test]
    fn capability_requires_the_provider_to_opt_in() {
        let opted_out = provider("opted-out", false);
        assert!(!provider_supports_model_fallback(
            &AppType::Claude,
            &opted_out
        ));
        let mut no_meta = provider("no-meta", true);
        no_meta.meta = None;
        assert!(!provider_supports_model_fallback(
            &AppType::Claude,
            &no_meta
        ));
    }

    #[test]
    fn capability_rejects_unsupported_and_official_routes() {
        let third_party = provider("third-party", true);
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

        let mut official = provider("official", true);
        official.id = crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string();
        official.category = Some("official".to_string());
        assert!(!provider_supports_model_fallback(
            &AppType::Codex,
            &official
        ));
    }

    #[test]
    fn no_ladder_preserves_provider_loop_order() {
        let providers = vec![
            provider("p1", false),
            provider("p2", false),
            provider("p3", false),
        ];
        let ladder_value = no_ladder();
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());

        assert_eq!(
            trace(&mut planner),
            vec![
                (0, None, AttemptKind::Primary),
                (1, None, AttemptKind::ProviderFallback),
                (2, None, AttemptKind::ProviderFallback),
            ]
        );
    }

    /// 广度优先的核心断言：同一个模型先扫完所有 Provider，才降到下一档。
    #[test]
    fn model_failures_sweep_all_providers_before_descending_the_ladder() {
        let providers = vec![
            provider("p1", true),
            provider("p2", true),
            provider("p3", true),
        ];
        let ladder_value = ladder("m1", &["m2", "m3"]);
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());

        assert_eq!(
            trace(&mut planner),
            vec![
                // 档位 0：各家用自己的映射解析 primary。
                (0, None, AttemptKind::Primary),
                (1, None, AttemptKind::ProviderFallback),
                (2, None, AttemptKind::ProviderFallback),
                // 档位 1：同一个 m2 再扫一遍所有 Provider。
                (0, Some("m2".into()), AttemptKind::ModelFallback),
                (1, Some("m2".into()), AttemptKind::ModelFallback),
                (2, Some("m2".into()), AttemptKind::ModelFallback),
                // 档位 2。
                (0, Some("m3".into()), AttemptKind::ModelFallback),
                (1, Some("m3".into()), AttemptKind::ModelFallback),
                (2, Some("m3".into()), AttemptKind::ModelFallback),
            ]
        );
    }

    /// 没有模型级失败时不下探：换个更差的模型救不了挂掉的上游，只会重复计费。
    #[test]
    fn provider_only_failures_never_descend_the_ladder() {
        let providers = vec![provider("p1", true), provider("p2", true)];
        let ladder_value = ladder("m1", &["m2"]);
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());

        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Provider, Some("m1"));
        assert_eq!(planner.next_attempt().unwrap().provider_index, 1);
        planner.record_failure(FailureScope::Provider, Some("m1"));
        assert!(planner.next_attempt().is_none());
    }

    /// 本档只要见过一次模型级失败就允许下探，哪怕其余几家是 Provider 故障。
    #[test]
    fn one_model_failure_in_a_tier_is_enough_to_descend() {
        let providers = vec![provider("p1", true), provider("p2", true)];
        let ladder_value = ladder("m1", &["m2"]);
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());

        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Model, Some("m1"));
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Provider, Some("m1"));

        let descended = planner.next_attempt().unwrap();
        assert_eq!(
            (
                descended.provider_index,
                descended.model_override.as_deref()
            ),
            (0, Some("m2"))
        );
    }

    #[test]
    fn request_and_client_abort_stop_permanently() {
        for scope in [FailureScope::Request, FailureScope::ClientAbort] {
            let providers = vec![provider("p1", true), provider("p2", true)];
            let ladder_value = ladder("m1", &["m2"]);
            let mut planner =
                RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());
            planner.next_attempt().unwrap();
            planner.record_failure(scope, Some("m1"));
            assert!(planner.next_attempt().is_none());
            assert!(planner.next_attempt().is_none());
        }
    }

    /// 出站模型未知或不在阶梯里时不下探，只把 Provider 扫完。
    #[test]
    fn missing_or_unknown_resolved_model_never_descends() {
        for resolved in [None, Some("unknown-model")] {
            let providers = vec![provider("p1", true), provider("p2", true)];
            let ladder_value = ladder("m1", &["m2"]);
            let mut planner =
                RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());
            planner.next_attempt().unwrap();
            planner.record_failure(FailureScope::Model, resolved);
            assert_eq!(planner.next_attempt().unwrap().provider_index, 1);
            planner.record_failure(FailureScope::Model, resolved);
            assert!(planner.next_attempt().is_none());
        }
    }

    #[test]
    fn zero_ladder_depth_disables_model_fallback() {
        let providers = vec![provider("p1", true), provider("p2", true)];
        let ladder_value = ladder("m1", &["m2"]);
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits {
                max_ladder_depth: 0,
                ..limits()
            },
        );
        assert_eq!(
            trace(&mut planner),
            vec![
                (0, None, AttemptKind::Primary),
                (1, None, AttemptKind::ProviderFallback),
            ]
        );
    }

    /// 不参与降级的 Provider 在降级档位被跳过，且不占用本档的扫描宽度。
    #[test]
    fn opted_out_providers_are_skipped_without_consuming_sweep_width() {
        let providers = vec![
            provider("p1", true),
            provider("p2", false),
            provider("p3", true),
        ];
        let ladder_value = ladder("m1", &["m2"]);
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits {
                max_provider_sweep_width: 2,
                ..limits()
            },
        );

        assert_eq!(
            trace(&mut planner),
            vec![
                // 档位 0 受宽度 2 限制，只扫两家。
                (0, None, AttemptKind::Primary),
                (1, None, AttemptKind::ProviderFallback),
                // 档位 1：p2 未参与被跳过，宽度让给 p3。
                (0, Some("m2".into()), AttemptKind::ModelFallback),
                (2, Some("m2".into()), AttemptKind::ModelFallback),
            ]
        );
    }

    /// 扫描宽度是**每档**的预算，不是整个请求的 Provider 总额度——
    /// 否则光扫完 primary 档就会耗光，永远走不到下一档模型。
    #[test]
    fn sweep_width_applies_per_tier_not_across_the_whole_request() {
        let providers = vec![
            provider("p1", true),
            provider("p2", true),
            provider("p3", true),
        ];
        let ladder_value = ladder("m1", &["m2"]);
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits {
                max_provider_sweep_width: 2,
                ..limits()
            },
        );

        let steps = trace(&mut planner);
        assert_eq!(steps.len(), 4);
        assert!(steps[2].1.as_deref() == Some("m2"));
    }

    #[test]
    fn total_attempt_cap_stops_the_sweep() {
        let providers = vec![
            provider("p1", true),
            provider("p2", true),
            provider("p3", true),
        ];
        let ladder_value = ladder("m1", &["m2", "m3"]);
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits {
                max_total_attempts: 4,
                ..limits()
            },
        );
        assert_eq!(trace(&mut planner).len(), 4);
    }

    #[test]
    fn exhausted_wall_clock_budget_stops_the_sweep() {
        let providers = vec![provider("p1", true), provider("p2", true)];
        let ladder_value = ladder("m1", &["m2"]);
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits {
                total_budget: Some(std::time::Duration::ZERO),
                ..limits()
            },
        );
        assert!(planner.next_attempt().is_none());
    }

    #[test]
    fn default_limits_do_not_truncate_provider_only_queues() {
        let providers = (0..7)
            .map(|index| provider(&format!("p{index}"), false))
            .collect::<Vec<_>>();
        let ladder_value = no_ladder();
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits::default(),
        );
        assert_eq!(trace(&mut planner).len(), 7);
    }

    #[test]
    fn discarded_attempt_rolls_back_budget_and_reaches_third_provider() {
        let providers = vec![
            provider("p1", false),
            provider("p2", false),
            provider("p3", false),
        ];
        let ladder_value = no_ladder();
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &ladder_value,
            RouteAttemptLimits {
                max_provider_sweep_width: 2,
                ..limits()
            },
        );

        assert_eq!(planner.next_attempt().unwrap().provider_index, 0);
        planner.record_failure(FailureScope::Provider, None);
        assert_eq!(planner.next_attempt().unwrap().provider_index, 1);
        planner.discard_current_attempt();
        assert_eq!(planner.next_attempt().unwrap().provider_index, 2);
    }

    #[test]
    fn diagnostic_model_rejection_requires_structured_upstream_evidence() {
        use crate::proxy::ProxyError;
        for (status, body, expected) in [
            (400, r#"{"error":{"code":"invalid_model"}}"#, true),
            (429, r#"{"rate_limit":{"scope":"model"}}"#, true),
            (404, r#"{"error":{"message":"model not found"}}"#, false),
            (403, r#"{"error":{"param":"model"}}"#, false),
        ] {
            let error = ProxyError::UpstreamError {
                status,
                body: Some(body.to_owned()),
            };
            assert_eq!(super::has_structured_model_error(&error), expected);
        }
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
        for status in [401, 403] {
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
    fn classifier_prioritizes_structured_model_evidence_over_server_status() {
        // Regression from a real AI Hub relay response observed end-to-end.
        assert!(is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 503,
                body: Some(
                    r#"{"error":{"code":"model_not_found","type":"new_api_error"}}"#.to_string(),
                ),
            }
        ));
        assert!(is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 500,
                body: Some(r#"{"error":{"code":"model_unavailable"}}"#.to_string()),
            }
        ));
        assert!(!is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 403,
                body: Some(r#"{"error":{"code":"model_not_found"}}"#.to_string()),
            }
        ));
        assert!(!is_model_scoped_error(
            &crate::proxy::ProxyError::UpstreamError {
                status: 503,
                body: Some(r#"{"error":{"message":"upstream overloaded"}}"#.to_string()),
            }
        ));
    }

    #[test]
    fn mapped_outbound_model_selects_chain_not_client_alias() {
        let providers = vec![provider("p1", true)];
        let ladder_value = ladder("gpt-5.6-sol", &["glm-5.2"]);
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Model, Some("gpt-5.6-sol"));
        assert_eq!(
            planner.next_attempt().unwrap().model_override.as_deref(),
            Some("glm-5.2")
        );
        assert_eq!(planner.ladder_primary(), Some("gpt-5.6-sol"));
    }

    #[tokio::test]
    async fn model_breakers_are_isolated_and_persist_model_health() {
        let db = Arc::new(Database::memory().expect("memory database"));
        for id in ["p1", "p2"] {
            db.save_provider("claude", &provider(id, true))
                .expect("save provider");
        }
        let registry = ModelBreakerRegistry::with_config(
            db.clone(),
            CircuitBreakerConfig {
                failure_threshold: 1,
                min_requests: u32::MAX,
                timeout_seconds: 60,
                ..CircuitBreakerConfig::default()
            },
        );
        let permit = registry.allow("p1", "claude", "m1").await;
        assert!(permit.allowed);
        registry
            .record_failure(
                "p1",
                "claude",
                "m1",
                permit.used_half_open_permit,
                "missing",
            )
            .await;
        assert!(!registry.allow("p1", "claude", "m1").await.allowed);
        assert!(registry.allow("p1", "claude", "m2").await.allowed);
        assert!(registry.allow("p2", "claude", "m1").await.allowed);
        assert_eq!(
            registry.state("p1", "claude", "m1").await,
            Some(CircuitState::Open)
        );
        let health = db
            .get_model_route_health("p1", "claude", "m1")
            .await
            .expect("model health");
        assert!(!health.is_healthy);
        assert_eq!(health.consecutive_failures, 1);
    }

    #[tokio::test]
    async fn model_success_recovers_health_and_half_open_neutral_release_frees_permit() {
        let db = Arc::new(Database::memory().expect("memory database"));
        db.save_provider("claude", &provider("p1", true))
            .expect("save provider");
        let registry = ModelBreakerRegistry::with_config(
            db.clone(),
            CircuitBreakerConfig {
                failure_threshold: 1,
                success_threshold: 1,
                timeout_seconds: 0,
                min_requests: u32::MAX,
                ..CircuitBreakerConfig::default()
            },
        );
        registry
            .record_failure("p1", "claude", "m1", false, "missing")
            .await;
        let probe = registry.allow("p1", "claude", "m1").await;
        assert!(probe.allowed && probe.used_half_open_permit);
        registry.release_neutral("p1", "claude", "m1", true).await;
        let replacement = registry.allow("p1", "claude", "m1").await;
        assert!(replacement.allowed && replacement.used_half_open_permit);
        registry.record_success("p1", "claude", "m1", true).await;
        assert_eq!(
            registry.state("p1", "claude", "m1").await,
            Some(CircuitState::Closed)
        );
        assert!(
            db.get_model_route_health("p1", "claude", "m1")
                .await
                .expect("model health")
                .is_healthy
        );
    }

    /// 模型熔断器拒绝某一格时，跳的是**同档的下一个 Provider**，
    /// 而不是同 Provider 的下一个模型。
    #[test]
    fn discarded_open_fallback_moves_to_the_next_provider_in_the_same_tier() {
        let providers = vec![provider("p1", true), provider("p2", true)];
        let ladder_value = ladder("m1", &["m2", "m3"]);
        let mut planner =
            RouteAttemptPlanner::new(&providers, &AppType::Claude, &ladder_value, limits());
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Model, Some("m1"));
        planner.next_attempt().unwrap();
        planner.record_failure(FailureScope::Model, Some("m1"));

        let first_fallback = planner.next_attempt().unwrap();
        assert_eq!(
            (
                first_fallback.provider_index,
                first_fallback.model_override.as_deref()
            ),
            (0, Some("m2"))
        );
        planner.discard_current_model_attempt(Some("m2"));
        let second = planner.next_attempt().unwrap();
        assert_eq!(
            (second.provider_index, second.model_override.as_deref()),
            (1, Some("m2"))
        );
    }

    /// 模型熔断跳过也能解析主链，且只对真正发出的尝试计费预算。
    #[test]
    fn open_model_tiers_allow_descent_without_consuming_attempt_budget() {
        let providers = vec![provider("p1", true)];
        let policy = ladder("m1", &["m2", "m3"]);
        let mut planner = RouteAttemptPlanner::new(
            &providers,
            &AppType::Claude,
            &policy,
            RouteAttemptLimits {
                max_total_attempts: 1,
                ..limits()
            },
        );
        assert_eq!(planner.next_attempt().unwrap().model_override, None);
        planner.discard_current_model_attempt(Some("m1"));
        assert_eq!(
            planner.next_attempt().unwrap().model_override.as_deref(),
            Some("m2")
        );
        planner.discard_current_model_attempt(Some("m2"));
        // Duplicate feedback must not decrement budgets or move the planner twice.
        planner.discard_current_model_attempt(Some("m2"));
        assert_eq!(
            planner.next_attempt().unwrap().model_override.as_deref(),
            Some("m3")
        );
        assert_eq!(planner.ladder_primary(), Some("m1"));
        planner.record_failure(FailureScope::Model, Some("m3"));
        assert!(planner.next_attempt().is_none());
    }

    /// 重启后熔断状态必须能从持久化的健康度重建。
    #[tokio::test]
    async fn breakers_rehydrate_open_state_from_persisted_health() {
        let db = Arc::new(Database::memory().expect("memory database"));
        db.save_provider("claude", &provider("p1", true))
            .expect("save provider");
        let config = CircuitBreakerConfig {
            failure_threshold: 2,
            timeout_seconds: 600,
            min_requests: u32::MAX,
            ..CircuitBreakerConfig::default()
        };

        // 第一个 registry 把 m1 打到熔断，并落库。
        let before_restart = ModelBreakerRegistry::with_config(db.clone(), config.clone());
        for _ in 0..2 {
            let permit = before_restart.allow("p1", "claude", "m1").await;
            before_restart
                .record_failure("p1", "claude", "m1", permit.used_half_open_permit, "dead")
                .await;
        }
        assert!(!before_restart.allow("p1", "claude", "m1").await.allowed);

        // 模拟重启：全新 registry，内存里没有任何熔断器。
        let after_restart = ModelBreakerRegistry::with_config(db.clone(), config.clone());
        assert!(!after_restart.allow("p1", "claude", "m1").await.allowed);
        assert_eq!(
            after_restart.state("p1", "claude", "m1").await,
            Some(CircuitState::Open)
        );
        // 未受影响的模型不该被牵连。
        assert!(after_restart.allow("p1", "claude", "m2").await.allowed);
    }

    /// 冷却期已过的记录重建为可探测状态，不会把恢复了的模型无限期关在门外。
    #[tokio::test]
    async fn rehydrated_breaker_probes_again_once_cooldown_elapsed() {
        let db = Arc::new(Database::memory().expect("memory database"));
        db.save_provider("claude", &provider("p1", true))
            .expect("save provider");
        let config = CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            min_requests: u32::MAX,
            ..CircuitBreakerConfig::default()
        };

        let before_restart = ModelBreakerRegistry::with_config(db.clone(), config.clone());
        let permit = before_restart.allow("p1", "claude", "m1").await;
        before_restart
            .record_failure("p1", "claude", "m1", permit.used_half_open_permit, "dead")
            .await;

        let after_restart = ModelBreakerRegistry::with_config(db.clone(), config);
        assert!(after_restart.allow("p1", "claude", "m1").await.allowed);
    }
}
