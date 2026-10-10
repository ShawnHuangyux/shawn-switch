//! Universal Provider 退役兼容性保障（trim batch-3 §4.5）
//!
//! 老的 `universal_providers` settings 行和当年同步出去的 `universal-*` 子供应商
//! 在 Universal Provider 功能下线后必须原样可用：
//!
//! 1. 带着老数据的库能正常初始化（重新打开同一个库不报错）；
//! 2. 子供应商就是普通供应商，`ProviderService::list` 照常返回；
//! 3. 能切换到它；
//! 4. 能加入故障转移队列；
//! 5. legacy 的 `universal_providers` 行不被迁移 / 清理（表保留，不写清理迁移）。

use serde_json::json;

use cc_switch_lib::{AppType, Provider, ProviderService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

/// 退役前写进 settings 表的老 `universal_providers` 行（含一条 claude 记录）。
const LEGACY_UNIVERSAL_ROW: &str = r#"{"u1":{"id":"u1","name":"Legacy Universal","providerType":"newapi","apps":{"claude":true,"codex":false,"gemini":false},"baseUrl":"https://api.example.com","apiKey":"sk-legacy","models":{},"createdAt":1,"sortIndex":0}}"#;

const CHILD_ID: &str = "universal-claude-u1";

#[test]
fn legacy_universal_row_and_synced_child_still_list_switch_and_failover() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    // ── 退役前的库：一条 universal_providers 行 + 一个已同步的子供应商 ──
    {
        let state = create_test_state().expect("create test state");
        state
            .db
            .set_setting("universal_providers", LEGACY_UNIVERSAL_ROW)
            .expect("seed legacy universal row");
        state
            .db
            .save_provider(
                AppType::Claude.as_str(),
                &Provider::with_id(
                    CHILD_ID.to_string(),
                    "Legacy Universal".to_string(),
                    json!({
                        "env": {
                            "ANTHROPIC_BASE_URL": "https://api.example.com",
                            "ANTHROPIC_AUTH_TOKEN": "sk-legacy"
                        }
                    }),
                    None,
                ),
            )
            .expect("seed synced child provider");
    }

    // ── 功能下线后重新启动：同一个老库必须能正常打开 ──
    let state = create_test_state().expect("re-init legacy database");

    let providers = ProviderService::list(&state, AppType::Claude).expect("list claude providers");
    let child = providers
        .get(CHILD_ID)
        .expect("synced universal child is listed as a normal provider");
    assert_eq!(child.name, "Legacy Universal");

    // 能切换到它
    ProviderService::switch(&state, AppType::Claude, CHILD_ID).expect("switch to synced child");
    assert_eq!(
        ProviderService::current(&state, AppType::Claude).expect("current provider"),
        CHILD_ID
    );

    // 能加入故障转移队列
    state
        .db
        .add_to_failover_queue(AppType::Claude.as_str(), CHILD_ID)
        .expect("add synced child to failover queue");
    let queue = state
        .db
        .get_failover_queue(AppType::Claude.as_str())
        .expect("read failover queue");
    assert!(
        queue.iter().any(|item| item.provider_id == CHILD_ID),
        "synced child should be in the failover queue: {queue:?}"
    );
    let failover_providers = state
        .db
        .get_failover_providers(AppType::Claude.as_str())
        .expect("read failover providers");
    assert!(
        failover_providers.iter().any(|p| p.id == CHILD_ID),
        "synced child should be resolvable for failover"
    );

    // legacy 行原样保留：退役只删访问路径，不做数据清理
    assert_eq!(
        state
            .db
            .get_setting("universal_providers")
            .expect("read legacy universal row")
            .as_deref(),
        Some(LEGACY_UNIVERSAL_ROW),
        "the legacy universal_providers row must be preserved untouched"
    );
}
