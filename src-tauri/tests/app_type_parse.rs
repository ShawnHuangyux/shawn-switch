use std::str::FromStr;

use cc_switch_lib::AppType;

#[test]
fn parse_known_apps_case_insensitive_and_trim() {
    assert!(matches!(AppType::from_str("claude"), Ok(AppType::Claude)));
    assert!(matches!(AppType::from_str("codex"), Ok(AppType::Codex)));
    assert!(matches!(
        AppType::from_str("grokbuild"),
        Ok(AppType::GrokBuild)
    ));
    assert!(matches!(
        AppType::from_str("Grok-Build"),
        Ok(AppType::GrokBuild)
    ));
    assert!(matches!(
        AppType::from_str(" ClAuDe \n"),
        Ok(AppType::Claude)
    ));
    assert!(matches!(AppType::from_str("\tcoDeX\t"), Ok(AppType::Codex)));
}

#[test]
fn parse_unknown_app_returns_localized_error_message() {
    let err = AppType::from_str("unknown").unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("可选值") || msg.contains("Allowed"));
    assert!(msg.contains("unknown"));
}

/// 退役应用字符串必须仍可解析（trim-plan 3.2）：老 DB、老 settings.json、
/// 老 deeplink 里都有；退役只影响管理入口，不能影响枚举解析。
#[test]
fn parse_retired_app_ids_still_succeed() {
    assert!(matches!(
        AppType::from_str("opencode"),
        Ok(AppType::OpenCode)
    ));
    assert!(matches!(
        AppType::from_str("openclaw"),
        Ok(AppType::OpenClaw)
    ));
    assert!(matches!(AppType::from_str("hermes"), Ok(AppType::Hermes)));
    assert!(matches!(AppType::from_str("pi"), Ok(AppType::Pi)));

    // serde 兼容性（老 config/settings 反序列化）同步验证
    for (raw, expected) in [
        ("\"opencode\"", AppType::OpenCode),
        ("\"openclaw\"", AppType::OpenClaw),
        ("\"hermes\"", AppType::Hermes),
        ("\"pi\"", AppType::Pi),
    ] {
        assert_eq!(serde_json::from_str::<AppType>(raw).unwrap(), expected);
    }
}

/// 退役应用标记/活跃集合的边界，防止 active()/is_retired() 与 FromStr 分叉。
#[test]
fn retired_flags_match_plan() {
    for app in ["opencode", "openclaw", "hermes", "pi"] {
        let ty = AppType::from_str(app).unwrap();
        assert!(ty.is_retired(), "{app} should be retired");
        assert!(ty.is_additive_mode(), "{app} should remain additive mode");
    }
    let active: Vec<String> = AppType::active().map(|a| a.as_str().to_string()).collect();
    assert_eq!(active, ["claude", "claude-desktop", "codex"]);

    // Gemini CLI / Grok Build are fully retired (trim v5 D1). They were switch-mode
    // apps, so they stay out of the additive group.
    for app in ["gemini", "grokbuild"] {
        let ty = AppType::from_str(app).unwrap();
        assert!(!ty.is_managed(), "{app} should not be managed");
        assert!(ty.is_retired(), "{app} should be retired");
        assert!(!ty.is_additive_mode(), "{app} should remain switch mode");
        assert!(!ty.supports_local_proxy(), "{app} has no local proxy route");
    }
    for ty in AppType::all() {
        assert_eq!(
            ty.is_managed(),
            AppType::active().any(|a| a == ty),
            "is_managed() must match active() for {ty:?}"
        );
    }
}
