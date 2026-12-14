//! Workspace fallback regressions: immutable policy, actual proxy requests and recovery.
use super::activation_tests::{connection, fixture, IsolatedHome};
use super::*;
use serial_test::serial;

fn review_fallback_policy(primary: &str, backup: &str) -> crate::provider::ModelFallbackPolicy {
    crate::provider::ModelFallbackPolicy {
        enabled: true,
        chains: vec![crate::provider::ModelFallbackChain {
            primary_model: primary.into(),
            fallback_models: vec![backup.into()],
        }],
    }
}

#[tokio::test]
#[serial]
async fn review_fallback_replays_journals_written_before_selection_policy_existed() {
    let _home = IsolatedHome::new();
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let old_payload = json!(["connection", 1, [{"appId":"claude","modelId":"primary"}]]);
    let run = ActivationRun {
        operation_id: "workspace-0-legacy-policy".into(),
        connection_id: "connection".into(),
        revision: 1,
        state: "completed".into(),
        items: vec![],
    };
    let mut doc = WorkspaceDoc::default();
    doc.journals.push(Journal {
        operation_id: run.operation_id.clone(),
        payload_hash: fingerprint(serde_json::to_string(&old_payload).unwrap().as_bytes()),
        state: "completed".into(),
        created_at: "fixture".into(),
    });
    doc.runs.push(run.clone());
    save(&db, &doc).unwrap();
    let selection = Selection {
        app_id: "claude".into(),
        model_id: "primary".into(),
        model_fallback_policy: None,
    };
    let replay = activate(
        &state,
        run.operation_id.clone(),
        "connection".into(),
        1,
        vec![selection.clone()],
    )
    .await
    .expect("legacy replay must retain its original payload hash");
    assert_eq!(replay.state, "completed");
    let changed = Selection {
        model_fallback_policy: Some(review_fallback_policy("primary", "backup")),
        ..selection
    };
    assert!(matches!(
        activate(
            &state,
            run.operation_id,
            "connection".into(),
            1,
            vec![changed]
        )
        .await,
        Err(AppError::Conflict(_))
    ));
}

#[tokio::test]
#[serial]
async fn review_fallback_invalid_policy_is_rejected_before_connection_or_network_lookup() {
    let _home = IsolatedHome::new();
    let db = Database::memory().unwrap();
    let result = validate_selections(
        &db,
        "missing",
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "primary".into(),
            model_fallback_policy: Some(crate::provider::ModelFallbackPolicy {
                enabled: true,
                chains: vec![],
            }),
        }],
    )
    .await;
    assert!(
        matches!(result, Err(AppError::InvalidInput(_))),
        "invalid policy must fail at the input boundary, got {result:?}"
    );
}

#[tokio::test]
#[serial]
async fn review_fallback_failed_probe_preserves_active_policy() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let old = review_fallback_policy("old-primary", "old-backup");
    let mut doc = load(&db).unwrap();
    doc.model_fallback_policies
        .insert("claude".into(), old.clone());
    save(&db, &doc).unwrap();
    let run = activate(
        &state,
        "workspace-0-policy-probe-failure".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "unavailable".into(),
            model_fallback_policy: Some(review_fallback_policy("new-primary", "new-backup")),
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "failed");
    assert_eq!(policy_for_app(&db, "claude").unwrap(), Some(old));
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_fallback_restore_returns_exact_previous_policy() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let old = review_fallback_policy("old-primary", "old-backup");
    let mut doc = load(&db).unwrap();
    doc.model_fallback_policies
        .insert("claude".into(), old.clone());
    save(&db, &doc).unwrap();
    let run = activate(
        &state,
        "workspace-0-policy-restore".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "primary".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    assert_eq!(policy_for_app(&db, "claude").unwrap(), None);
    restore_client_target(&state, "claude", 1, Some(&run.operation_id))
        .await
        .unwrap();
    assert_eq!(policy_for_app(&db, "claude").unwrap(), Some(old));
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_fallback_native_clients_use_real_proxy_and_descend_to_backup() {
    use axum::{routing::post, Router};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };
    let rejected = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(Mutex::new(Vec::<String>::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let route = {
        let rejected = rejected.clone();
        let observed = observed.clone();
        post(move |axum::Json(body): axum::Json<Value>| {
            let rejected = rejected.clone();
            let observed = observed.clone();
            async move {
                let model = body["model"].as_str().unwrap_or_default().to_owned();
                observed.lock().unwrap().push(model.clone());
                if rejected.load(Ordering::Relaxed) && model == "primary" {
                    return (
                        axum::http::StatusCode::SERVICE_UNAVAILABLE,
                        axum::Json(
                            json!({"error":{"code":"model_unavailable","message":"model unavailable"}}),
                        ),
                    );
                }
                let value = if body.get("input").is_some() {
                    json!({"id":"resp_fixture","object":"response","status":"completed","model":model,"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":format!("OK:{model}")}]}],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}})
                } else {
                    json!({"id":"msg_fixture","type":"message","role":"assistant","model":model,"content":[{"type":"text","text":format!("OK:{model}")}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}})
                };
                (axum::http::StatusCode::OK, axum::Json(value))
            }
        })
    };
    let router = Router::new()
        .route("/v1/messages", route.clone())
        .route("/v1/responses", route);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    for (app, protocol, endpoint) in [
        ("claude", Protocol::Messages, "v1/messages"),
        ("codex", Protocol::Responses, "v1/responses"),
        #[cfg(any(target_os = "macos", windows))]
        (
            "claude-desktop",
            Protocol::Messages,
            "claude-desktop/v1/messages",
        ),
    ] {
        let _home = IsolatedHome::new();
        rejected.store(false, Ordering::Relaxed);
        let db = Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        let mut config = db.get_proxy_config().await.unwrap();
        config.listen_port = 0;
        db.update_proxy_config(config).await.unwrap();
        let c = connection(&db, &base, protocol);
        let policy = review_fallback_policy("primary", "backup");
        let run = activate(
            &state,
            format!("workspace-0-fallback-native-{app}"),
            c.id,
            1,
            vec![Selection {
                app_id: app.into(),
                model_id: "primary".into(),
                model_fallback_policy: Some(policy.clone()),
            }],
        )
        .await
        .unwrap();
        assert_eq!(run.items[0].state, "succeeded", "{app}: {run:?}");
        assert!(
            state.proxy_service.is_running().await,
            "{app} must use the local model-fallback engine"
        );
        if app != "claude-desktop" {
            assert!(db.get_proxy_config_for_app(app).await.unwrap().enabled);
        }
        let provider = db
            .get_provider_by_id(&db.get_current_provider(app).unwrap().unwrap(), app)
            .unwrap()
            .unwrap();
        assert!(
            crate::proxy::model_fallback::provider_supports_model_fallback(
                &app_type(app).unwrap(),
                &provider
            ),
            "{app} provider gate must permit fallback"
        );
        assert_eq!(policy_for_app(&db, app).unwrap(), Some(policy));
        let config = db.get_proxy_config().await.unwrap();
        let url = format!("http://127.0.0.1:{}/{endpoint}", config.listen_port);
        if app == "claude" {
            let live: Value =
                serde_json::from_slice(&fs::read(get_claude_settings_path()).unwrap()).unwrap();
            assert!(live["env"]["ANTHROPIC_BASE_URL"]
                .as_str()
                .unwrap()
                .starts_with("http://127.0.0.1:"));
        } else if app == "codex" {
            assert!(
                fs::read_to_string(crate::codex_config::get_codex_config_path())
                    .unwrap()
                    .contains(&format!("127.0.0.1:{}", config.listen_port))
            );
        }
        observed.lock().unwrap().clear();
        rejected.store(true, Ordering::Relaxed);
        let model = if app == "claude-desktop" {
            "claude-sonnet-4-6"
        } else {
            "primary"
        };
        let body = if app == "codex" {
            // Desktop can restore an official selection even in a new chat.
            // The real proxy must bind primary first and still descend to backup.
            json!({"model":"gpt-6.1-sol","input":"hello","stream":false})
        } else {
            json!({"model":model,"max_tokens":16,"stream":false,"messages":[{"role":"user","content":"hello"}]})
        };
        let token = if app == "claude-desktop" {
            db.get_setting("claude_desktop_gateway_token")
                .unwrap()
                .unwrap()
        } else {
            "cc-switch-proxy".into()
        };
        let response = reqwest::Client::new()
            .post(url)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let response_text = response.text().await.unwrap();
        assert!(status.is_success(), "{app}: {status}: {response_text}");
        assert!(
            response_text.contains("OK:backup"),
            "{app}: must return the fallback's marked content: {response_text}"
        );
        assert_eq!(
            *observed.lock().unwrap(),
            vec!["primary", "backup"],
            "{app}: actual upstream model attempts"
        );
        assert_eq!(
            db.get_current_provider(app).unwrap().as_deref(),
            Some(provider.id.as_str()),
            "model fallback must not switch providers"
        );
        state
            .proxy_service
            .stop_with_restore_keep_state()
            .await
            .unwrap();
    }
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_fallback_binding_updates_and_restore_keep_prior_policy_generation() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    write_private(&get_claude_settings_path(), b"{}").unwrap();
    let c = connection(&db, &base, Protocol::Messages);
    let first_policy = review_fallback_policy("first", "first-backup");
    let second_policy = review_fallback_policy("second", "second-backup");
    for (operation, model, policy) in [
        ("first", "first", first_policy.clone()),
        ("second", "second", second_policy.clone()),
    ] {
        let run = activate(
            &state,
            format!("workspace-0-policy-generation-{operation}"),
            c.id.clone(),
            1,
            vec![Selection {
                app_id: "claude".into(),
                model_id: model.into(),
                model_fallback_policy: Some(policy),
            }],
        )
        .await
        .unwrap();
        assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    }
    let current = db.get_current_provider("claude").unwrap().unwrap();
    let live = fs::read(get_claude_settings_path()).unwrap();
    let failed = activate(
        &state,
        "workspace-0-policy-generation-failed".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "unavailable".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(failed.items[0].state, "failed");
    assert_eq!(policy_for_app(&db, "claude").unwrap(), Some(second_policy));
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some(current.as_str())
    );
    assert_eq!(fs::read(get_claude_settings_path()).unwrap(), live);
    restore_client_target(
        &state,
        "claude",
        1,
        Some("workspace-0-policy-generation-second"),
    )
    .await
    .unwrap();
    assert_eq!(
        policy_for_app(&db, "claude").unwrap(),
        Some(first_policy.clone())
    );
    let provider = db
        .get_provider_by_id(
            &db.get_current_provider("claude").unwrap().unwrap(),
            "claude",
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        policy_for_provider(&db, "claude", &provider).unwrap(),
        Some(first_policy)
    );
    state
        .proxy_service
        .stop_with_restore_keep_state()
        .await
        .unwrap();
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_fallback_context_uses_binding_policy_and_clears_advanced_ladder() {
    use crate::proxy::{handler_context::RequestContext, server::ProxyState};
    use std::sync::Arc;
    use tokio::sync::RwLock;
    let _home = IsolatedHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let c = connection(&db, "https://example.invalid/v1", Protocol::Messages);
    let global = review_fallback_policy("advanced", "advanced-backup");
    let pinned = review_fallback_policy("primary", "backup");
    let mut app_config = db.get_proxy_config_for_app("claude").await.unwrap();
    app_config.model_fallback_ladder = global.clone();
    app_config.auto_failover_enabled = true;
    app_config.max_ladder_depth = 4;
    db.update_proxy_config_for_app(app_config).await.unwrap();
    let mut doc = load(&db).unwrap();
    doc.model_fallback_policies.insert("claude".into(), global);
    save(&db, &doc).unwrap();
    let state = ProxyState {
        db: db.clone(),
        config: Arc::new(RwLock::new(db.get_proxy_config().await.unwrap())),
        status: Arc::new(RwLock::new(Default::default())),
        start_time: Arc::new(RwLock::new(None)),
        current_providers: Arc::new(RwLock::new(Default::default())),
        provider_router: Arc::new(crate::proxy::provider_router::ProviderRouter::new(
            db.clone(),
        )),
        gemini_shadow: Arc::new(Default::default()),
        codex_chat_history: Arc::new(Default::default()),
        app_handle: None,
        failover_manager: Arc::new(crate::proxy::failover_switch::FailoverSwitchManager::new(
            db.clone(),
        )),
    };
    for (id, policy) in [("pinned", Some(pinned.clone())), ("disabled", None)] {
        let provider = Provider::with_id(
            id.into(),
            "fixture".into(),
            json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":1,"modelId":"primary","modelFallbackPolicy":policy}}),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", id).unwrap();
        let context = RequestContext::new(
            &state,
            &json!({"model":"primary"}),
            &Default::default(),
            app_type("claude").unwrap(),
            "Claude",
            "claude",
        )
        .await
        .unwrap();
        assert_eq!(
            context.app_config.model_fallback_ladder,
            policy.clone().unwrap_or_default()
        );
        assert_eq!(
            context.app_config.max_ladder_depth,
            if policy.is_some() { 1 } else { 0 }
        );
        assert!(!context.app_config.auto_failover_enabled);
        assert_eq!(
            context.provider.meta.unwrap().model_fallback_enabled,
            Some(policy.is_some())
        );
    }
}
