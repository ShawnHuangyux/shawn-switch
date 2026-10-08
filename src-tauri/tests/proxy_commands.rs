use cc_switch_lib::{
    get_default_cost_multiplier_test_hook, get_pricing_model_source_test_hook,
    set_default_cost_multiplier_test_hook, set_pricing_model_source_test_hook, AppError,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn default_cost_multiplier_commands_round_trip() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    let default = get_default_cost_multiplier_test_hook(&state, "claude")
        .await
        .expect("read default multiplier");
    assert_eq!(default, "1");

    set_default_cost_multiplier_test_hook(&state, "claude", "1.5")
        .await
        .expect("set multiplier");
    let updated = get_default_cost_multiplier_test_hook(&state, "claude")
        .await
        .expect("read updated multiplier");
    assert_eq!(updated, "1.5");

    let err = set_default_cost_multiplier_test_hook(&state, "claude", "not-a-number")
        .await
        .expect_err("invalid multiplier should error");
    // 错误已改为 Localized 类型（支持 i18n）
    match err {
        AppError::Localized { key, .. } => {
            assert_eq!(key, "error.invalidMultiplier");
        }
        other => panic!("expected localized error, got {other:?}"),
    }
}

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn pricing_model_source_commands_round_trip() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    let default = get_pricing_model_source_test_hook(&state, "claude")
        .await
        .expect("read default pricing model source");
    assert_eq!(default, "response");

    set_pricing_model_source_test_hook(&state, "claude", "request")
        .await
        .expect("set pricing model source");
    let updated = get_pricing_model_source_test_hook(&state, "claude")
        .await
        .expect("read updated pricing model source");
    assert_eq!(updated, "request");

    let err = set_pricing_model_source_test_hook(&state, "claude", "invalid")
        .await
        .expect_err("invalid pricing model source should error");
    // 错误已改为 Localized 类型（支持 i18n）
    match err {
        AppError::Localized { key, .. } => {
            assert_eq!(key, "error.invalidPricingMode");
        }
        other => panic!("expected localized error, got {other:?}"),
    }
}

/// 保存路由设置（含模型降级阶梯）绝不能改动接管开关。
///
/// 路由设置面板只是把它读到的 `enabled` 原样回传；一旦它手里的是过期值，保存阶梯
/// 就会静默关掉接管。接管标志同时也是「编辑供应商弹窗要不要读 live 配置」的闸门，
/// 而接管投影下的 live 是被剥掉模型 env 的 —— 于是默认模型显示为空，保存即丢数据。
// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn update_proxy_config_ignores_enabled_from_payload() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    // 模拟：用户从主页打开了 Claude 接管。
    let mut enabled_config = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read claude proxy config");
    enabled_config.enabled = true;
    state
        .db
        .update_proxy_config_for_app(enabled_config)
        .await
        .expect("enable claude takeover");

    // 路由面板手里是接管打开之前的快照（enabled: false），用户在上面改了阶梯并保存。
    let stale = cc_switch_lib::AppProxyConfig {
        enabled: false,
        model_fallback_ladder: cc_switch_lib::ModelFallbackPolicy {
            enabled: true,
            chains: vec![cc_switch_lib::ModelFallbackChain {
                primary_model: "glm-5.4".to_string(),
                fallback_models: vec!["deepseek-v4-flash".to_string()],
            }],
        },
        ..state
            .db
            .get_proxy_config_for_app("claude")
            .await
            .expect("read claude proxy config")
    };

    cc_switch_lib::update_proxy_config_for_app_test_hook(&state, stale)
        .await
        .expect("save routing config");

    let saved = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read claude proxy config");

    assert!(
        saved.enabled,
        "保存路由设置不得关闭接管开关：它是编辑弹窗读不读 live 配置的闸门"
    );
    // 面板真正负责的字段照常写入。
    assert!(saved.model_fallback_ladder.enabled);
    assert_eq!(
        saved.model_fallback_ladder.chains[0].primary_model,
        "glm-5.4"
    );
}
