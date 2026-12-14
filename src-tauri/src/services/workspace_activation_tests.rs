use super::*;
use serial_test::serial;
pub(super) struct IsolatedHome {
    _dir: tempfile::TempDir,
    previous: Option<std::ffi::OsString>,
    #[cfg(windows)]
    previous_local_appdata: Option<std::ffi::OsString>,
    #[cfg(windows)]
    previous_appdata: Option<std::ffi::OsString>,
}
impl IsolatedHome {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        #[cfg(windows)]
        let previous_local_appdata = std::env::var_os("LOCALAPPDATA");
        #[cfg(windows)]
        let previous_appdata = std::env::var_os("APPDATA");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        #[cfg(windows)]
        {
            std::env::set_var("LOCALAPPDATA", dir.path().join("AppData").join("Local"));
            std::env::set_var("APPDATA", dir.path().join("AppData").join("Roaming"));
        }
        crate::settings::reload_settings().unwrap();
        Self {
            _dir: dir,
            previous,
            #[cfg(windows)]
            previous_local_appdata,
            #[cfg(windows)]
            previous_appdata,
        }
    }
}
impl Drop for IsolatedHome {
    fn drop(&mut self) {
        match &self.previous {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        };
        #[cfg(windows)]
        {
            match &self.previous_local_appdata {
                Some(v) => std::env::set_var("LOCALAPPDATA", v),
                None => std::env::remove_var("LOCALAPPDATA"),
            };
            match &self.previous_appdata {
                Some(v) => std::env::set_var("APPDATA", v),
                None => std::env::remove_var("APPDATA"),
            };
        }
        crate::settings::reload_settings().unwrap();
    }
}
pub(super) async fn fixture() -> (String, tokio::task::JoinHandle<()>) {
    use axum::{routing::post, Router};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router=Router::new().route("/v1/messages",post(|axum::Json(body):axum::Json<Value>|async move{
        if body["model"]=="unavailable"{return (axum::http::StatusCode::FORBIDDEN,axum::Json(json!({"error":{"message":"denied"}})));}
        (axum::http::StatusCode::OK,axum::Json(json!({"id":"msg_fixture","type":"message","role":"assistant","model":"model","content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}})))
    })).route("/v1/responses",post(||async{axum::Json(json!({"id":"resp_fixture","object":"response","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}]}))}));
    (
        format!("http://{addr}/v1"),
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() }),
    )
}
pub(super) fn connection(db: &Database, base: &str, protocol: Protocol) -> ConnectionSummary {
    save_connection(
        db,
        ConnectionDraft {
            id: None,
            name: "Company".into(),
            base_url: base.into(),
            api_key: Some("fake-key".into()),
            protocol,
        },
        None,
    )
    .unwrap()
}
#[tokio::test]
#[serial]
async fn codex_native_writes_real_toml_preserves_sections_and_restores_exact_bytes() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let path = crate::codex_config::get_codex_config_path();
    write_private(
        &path,
        b"theme = 'dark'\n[projects.'test']\ntrust_level = 'trusted'\n",
    )
    .unwrap();
    let original = fs::read(&path).unwrap();
    let c = connection(&db, &base, Protocol::Responses);
    let run = activate(
        &state,
        "workspace-0-codex-native".into(),
        c.id.clone(),
        1,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "company-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{:?}", run);
    let config: toml::Value = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(config["theme"].as_str(), Some("dark"));
    assert_eq!(config["model"].as_str(), Some("company-model"));
    assert_eq!(
        config["model_providers"]["custom"]["wire_api"].as_str(),
        Some("responses")
    );
    let auth: Value =
        serde_json::from_slice(&fs::read(crate::codex_config::get_codex_auth_path()).unwrap())
            .unwrap();
    assert_eq!(auth["OPENAI_API_KEY"], "fake-key");
    let projection = db
        .get_provider_by_id(
            &format!("workspace-{}-codex-1-workspace-0-codex-native", c.id),
            "codex",
        )
        .unwrap()
        .unwrap();
    assert!(is_workspace_provider(&projection));
    assert!(!serde_json::to_string(&projection_for_storage(&projection))
        .unwrap()
        .contains("fake-key"));
    restore_client_target(
        &state,
        "codex",
        1,
        load_status(&db)
            .unwrap()
            .clients
            .iter()
            .find(|c| c.app_id == "codex")
            .unwrap()
            .restore_operation_id
            .as_deref(),
    )
    .await
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), original);
    assert!(!crate::codex_config::get_codex_auth_path().exists());
    server.abort();
}
#[tokio::test]
#[serial]
async fn partial_failure_keeps_success_and_operation_id_cannot_change_payload() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-partial".into(),
        c.id.clone(),
        1,
        vec![
            Selection {
                app_id: "claude".into(),
                model_id: "good".into(),
                model_fallback_policy: None,
            },
            Selection {
                app_id: "codex".into(),
                model_id: "unavailable".into(),
                model_fallback_policy: None,
            },
        ],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded");
    assert_eq!(run.items[1].state, "failed");
    assert!(get_claude_settings_path().exists());
    assert!(!crate::codex_config::get_codex_config_path().exists());
    assert!(activate(
        &state,
        "workspace-0-partial".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "different".into(),
            model_fallback_policy: None,
        }]
    )
    .await
    .is_err());
    server.abort();
}
#[tokio::test]
#[serial]
async fn invalid_existing_toml_is_not_overwritten_and_current_is_compensated() {
    let _home = IsolatedHome::new();
    crate::settings::set_current_provider(&crate::app_config::AppType::Codex, None).unwrap();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Responses);
    let path = crate::codex_config::get_codex_config_path();
    write_private(&path, b"invalid=[").unwrap();
    let run = activate(
        &state,
        "workspace-0-broken".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "good".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "failed");
    assert_eq!(fs::read(path).unwrap(), b"invalid=[");
    assert!(crate::settings::get_current_provider(&crate::app_config::AppType::Codex).is_none());
    server.abort();
}

#[tokio::test]
#[serial]
async fn workspace_adopts_legacy_advanced_cli_takeover_without_manual_restore() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let legacy = Provider::with_id(
        "legacy-advanced".into(),
        "Legacy advanced provider".into(),
        json!({"env": {
            "ANTHROPIC_AUTH_TOKEN": "legacy-key",
            "ANTHROPIC_BASE_URL": "https://legacy.invalid"
        }}),
        None,
    );
    db.save_provider("claude", &legacy).unwrap();
    db.set_current_provider("claude", "legacy-advanced")
        .unwrap();
    let mut legacy_proxy = db.get_proxy_config_for_app("claude").await.unwrap();
    legacy_proxy.enabled = true;
    db.update_proxy_config_for_app(legacy_proxy).await.unwrap();

    let c = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-adopt-legacy".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "company-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();

    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    assert!(db
        .get_current_provider("claude")
        .unwrap()
        .unwrap()
        .starts_with("workspace-"));
    assert!(load(&db)
        .unwrap()
        .binding_backups
        .iter()
        .any(|backup| backup.app_id == "claude" && backup.committed));
    server.abort();
}

#[tokio::test]
#[serial]
async fn desktop_gateway_profile_and_all_seven_selection_combinations() {
    let (base, server) = fixture().await;
    #[cfg(any(target_os = "macos", windows))]
    let apps: &[&str] = &["claude", "codex", "claude-desktop"];
    #[cfg(not(any(target_os = "macos", windows)))]
    let apps: &[&str] = &["claude", "codex"];
    for mask in 1..(1usize << apps.len()) {
        let _home = IsolatedHome::new();
        let db = std::sync::Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        let mut config = db.get_proxy_config().await.unwrap();
        config.listen_port = 0;
        db.update_proxy_config(config).await.unwrap();
        let c = connection(&db, &base, Protocol::Messages);
        let selections = apps
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, app)| Selection {
                app_id: (*app).into(),
                model_id: "company-model".into(),
                model_fallback_policy: None,
            })
            .collect();
        let run = activate(
            &state,
            format!("workspace-0-combo-{mask}"),
            c.id.clone(),
            1,
            selections,
        )
        .await
        .unwrap();
        assert!(
            run.items.iter().all(|i| i.state == "succeeded"),
            "mask={mask} {run:?}"
        );
        for (i, app) in apps.iter().enumerate() {
            if mask & (1 << i) == 0 {
                assert!(db.get_current_provider(app).unwrap().is_none());
                continue;
            }
            assert!(db
                .get_current_provider(app)
                .unwrap()
                .unwrap()
                .starts_with("workspace-"));
            if *app == "claude-desktop" {
                let profile = crate::claude_desktop_config::get_config_library_path()
                    .unwrap()
                    .join(format!("{}.json", crate::claude_desktop_config::PROFILE_ID));
                let value: Value = serde_json::from_slice(&fs::read(profile).unwrap()).unwrap();
                assert!(value["inferenceGatewayBaseUrl"]
                    .as_str()
                    .unwrap()
                    .starts_with("http://127.0.0.1:"));
                assert!(!fs::read_to_string(paths_for(app).unwrap()[0].clone())
                    .unwrap()
                    .contains("fake-key"));
            }
        }
        for (i, app) in apps.iter().enumerate() {
            if mask & (1 << i) != 0 {
                restore_client_target(
                    &state,
                    app,
                    1,
                    load_status(&db)
                        .unwrap()
                        .clients
                        .iter()
                        .find(|c| c.app_id == *app)
                        .unwrap()
                        .restore_operation_id
                        .as_deref(),
                )
                .await
                .unwrap();
            }
        }
        if state.proxy_service.is_running().await {
            state.proxy_service.stop().await.unwrap();
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _home = IsolatedHome::new();
        let db = std::sync::Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        let c = connection(&db, &base, Protocol::Messages);
        let run = activate(
            &state,
            "workspace-0-desktop-unsupported".into(),
            c.id,
            1,
            vec![Selection {
                app_id: "claude-desktop".into(),
                model_id: "company-model".into(),
                model_fallback_policy: None,
            }],
        )
        .await
        .unwrap();
        assert_eq!(run.items[0].state, "failed");
        assert_eq!(run.items[0].code, "ACTIVATION_FAILED");
    }
    server.abort();
}
#[tokio::test]
#[serial]
async fn updating_owned_proxy_binding_preserves_previous_revision_until_commit() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    let first = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-first".into(),
        first.id.clone(),
        1,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "first-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded");
    let second = save_connection(
        &db,
        ConnectionDraft {
            id: Some(first.id.clone()),
            name: "Company".into(),
            base_url: base,
            api_key: Some("fake-new-key".into()),
            protocol: Protocol::Messages,
        },
        Some(1),
    )
    .unwrap();
    let run = activate(
        &state,
        "workspace-0-second".into(),
        first.id,
        second.revision,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "second-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    assert_eq!(
        load_status(&db)
            .unwrap()
            .clients
            .into_iter()
            .find(|c| c.app_id == "codex")
            .unwrap()
            .applied_revision,
        Some(2)
    );
    state
        .proxy_service
        .stop_with_restore_keep_state()
        .await
        .unwrap();
    server.abort();
}
#[cfg(any(target_os = "macos", windows))]
#[tokio::test]
#[serial]
async fn desktop_exit_restores_safe_files_and_resume_respects_external_edits() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    let c = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-desktop-life".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude-desktop".into(),
            model_id: "model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded");
    let profile = crate::claude_desktop_config::get_config_library_path()
        .unwrap()
        .join(format!("{}.json", crate::claude_desktop_config::PROFILE_ID));
    assert!(profile.exists());
    suspend_desktop_before_exit(&state).await.unwrap();
    assert!(!profile.exists());
    state.proxy_service.stop().await.unwrap();
    state.proxy_service.start().await.unwrap();
    resume_desktop_after_startup(&state).await.unwrap();
    assert!(profile.exists());
    suspend_desktop_before_exit(&state).await.unwrap();
    write_private(&profile, b"external").unwrap();
    assert!(resume_desktop_after_startup(&state).await.is_err());
    assert_eq!(fs::read(&profile).unwrap(), b"external");
    state.proxy_service.stop().await.unwrap();
    server.abort();
}
#[tokio::test]
#[serial]
async fn failed_same_revision_model_change_cannot_overwrite_committed_projection() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-original".into(),
        c.id.clone(),
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "original-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded");
    let old_id = db.get_current_provider("claude").unwrap().unwrap();
    let run = activate(
        &state,
        "workspace-0-failure".into(),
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
    assert_eq!(run.items[0].state, "failed");
    assert_eq!(
        db.get_current_provider("claude").unwrap(),
        Some(old_id.clone())
    );
    assert_eq!(
        db.get_provider_by_id(&old_id, "claude")
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_MODEL"],
        "original-model"
    );
    restore_client_target(
        &state,
        "claude",
        1,
        load_status(&db)
            .unwrap()
            .clients
            .iter()
            .find(|c| c.app_id == "claude")
            .unwrap()
            .restore_operation_id
            .as_deref(),
    )
    .await
    .unwrap();
    assert!(!get_claude_settings_path().exists());
    server.abort();
}
#[tokio::test]
#[serial]
async fn interrupted_first_activation_restores_without_committed_revision() {
    let _home = IsolatedHome::new();
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let requests = count.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = axum::Router::new().route(
        "/v1/messages",
        axum::routing::post(move || {
            let requests = requests.clone();
            async move {
                if requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    std::future::pending::<()>().await;
                }
                axum::Json(json!({"content":[{"type":"text","text":"OK"}]}))
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = std::sync::Arc::new(crate::store::AppState::new(db.clone()));
    let c = connection(&db, &format!("http://{address}/v1"), Protocol::Messages);
    let worker_state = state.clone();
    let worker = tokio::spawn(async move {
        activate(
            &worker_state,
            "workspace-0-interrupted-first".into(),
            c.id,
            1,
            vec![Selection {
                app_id: "claude".into(),
                model_id: "model".into(),
                model_fallback_policy: None,
            }],
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while count.load(std::sync::atomic::Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let ordinary = Provider::with_id(
        "ordinary".into(),
        "Ordinary".into(),
        json!({"env": {"ANTHROPIC_AUTH_TOKEN": "fixture", "ANTHROPIC_BASE_URL": "https://example.invalid"}}),
        None,
    );
    db.save_provider("claude", &ordinary).unwrap();
    let switch_state = state.clone();
    let switch = tokio::task::spawn_blocking(move || {
        crate::services::ProviderService::switch(
            &switch_state,
            crate::app_config::AppType::Claude,
            "ordinary",
        )
    });
    let switched = tokio::time::timeout(Duration::from_secs(2), switch)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(switched, Err(AppError::Conflict(_))),
        "ordinary switch must reject an in-flight workspace mutation: {switched:?}"
    );
    worker.abort();
    let _ = worker.await;
    recover_interrupted(&db).unwrap();
    let client = load_status(&db)
        .unwrap()
        .clients
        .into_iter()
        .find(|c| c.app_id == "claude")
        .unwrap();
    assert_eq!(client.applied_revision, None);
    assert_eq!(client.state, "needs_repair");
    // The real activation produced the backup and owned fingerprints; no
    // fabricated enabled/backup state is used to prove recovery.
    restore_client_target(
        &state,
        "claude",
        0,
        load_status(&db)
            .unwrap()
            .clients
            .iter()
            .find(|c| c.app_id == "claude")
            .unwrap()
            .restore_operation_id
            .as_deref(),
    )
    .await
    .unwrap();
    assert!(!get_claude_settings_path().exists());
    assert!(db.get_current_provider("claude").unwrap().is_none());
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_multi_client_recovery_remains_pending_and_stale_restore_is_rejected() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-multi".into(),
        c.id.clone(),
        1,
        vec![
            Selection {
                app_id: "claude".into(),
                model_id: "model".into(),
                model_fallback_policy: None,
            },
            Selection {
                app_id: "codex".into(),
                model_id: "model".into(),
                model_fallback_policy: None,
            },
        ],
    )
    .await
    .unwrap();
    assert!(run.items.iter().all(|i| i.state == "succeeded"), "{run:?}");
    // Crash fixture uses real activation-owned snapshots and backups; only
    // durable commit markers are reset to exercise two outstanding recoveries.
    let mut doc = load(&db).unwrap();
    for b in &mut doc.binding_backups {
        b.committed = false;
    }
    for r in &mut doc.runs {
        r.state = "needs_recovery".into();
    }
    save(&db, &doc).unwrap();
    restore_client_target(
        &state,
        "claude",
        1,
        load_status(&db)
            .unwrap()
            .clients
            .iter()
            .find(|c| c.app_id == "claude")
            .unwrap()
            .restore_operation_id
            .as_deref(),
    )
    .await
    .unwrap();
    let doc = load(&db).unwrap();
    assert_eq!(
        doc.runs
            .iter()
            .find(|r| r.operation_id == "workspace-0-multi")
            .unwrap()
            .state,
        "needs_recovery",
        "another client still owns an uncommitted recovery backup"
    );
    assert_eq!(
        doc.journals
            .iter()
            .find(|j| j.operation_id == "workspace-0-multi")
            .unwrap()
            .state,
        "needs_recovery"
    );
    assert!(load_status(&db)
        .unwrap()
        .clients
        .iter()
        .any(|c| c.app_id == "codex" && c.state == "needs_repair"));
    restore_client_target(
        &state,
        "codex",
        1,
        load_status(&db)
            .unwrap()
            .clients
            .iter()
            .find(|c| c.app_id == "codex")
            .unwrap()
            .restore_operation_id
            .as_deref(),
    )
    .await
    .unwrap();
    assert_eq!(
        load(&db)
            .unwrap()
            .runs
            .iter()
            .find(|r| r.operation_id == "workspace-0-multi")
            .unwrap()
            .state,
        "completed"
    );
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_pending_restore_without_target_fails_closed() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let run = activate(
        &state,
        "workspace-0-pending".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded");
    let mut doc = load(&db).unwrap();
    doc.binding_backups[0].committed = false;
    doc.runs[0].state = "needs_recovery".into();
    save(&db, &doc).unwrap();
    let before = fs::read(get_claude_settings_path()).unwrap();
    assert!(
        matches!(
            restore_client(&state, "claude", 1).await,
            Err(AppError::Conflict(_))
        ),
        "legacy restore must not guess pending target"
    );
    assert_eq!(fs::read(get_claude_settings_path()).unwrap(), before);
    let target = load_status(&db)
        .unwrap()
        .clients
        .into_iter()
        .find(|c| c.app_id == "claude")
        .unwrap()
        .restore_operation_id;
    assert_eq!(target.as_deref(), Some("workspace-0-pending"));
    assert!(matches!(
        restore_client_target(&state, "claude", 1, Some("workspace-0-stale")).await,
        Err(AppError::Conflict(_))
    ));
    assert_eq!(fs::read(get_claude_settings_path()).unwrap(), before);
    restore_client_target(&state, "claude", 1, target.as_deref())
        .await
        .unwrap();
    assert!(!get_claude_settings_path().exists());
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_same_revision_new_binding_rejects_old_committed_target() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    for (id, model) in [
        ("workspace-0-cas-a", "first"),
        ("workspace-0-cas-b", "second"),
    ] {
        let run = activate(
            &state,
            id.into(),
            c.id.clone(),
            1,
            vec![Selection {
                app_id: "claude".into(),
                model_id: model.into(),
                model_fallback_policy: None,
            }],
        )
        .await
        .unwrap();
        assert_eq!(run.items[0].state, "succeeded");
    }
    let before = fs::read(get_claude_settings_path()).unwrap();
    let current = db.get_current_provider("claude").unwrap();
    let client = load_status(&db)
        .unwrap()
        .clients
        .into_iter()
        .find(|c| c.app_id == "claude")
        .unwrap();
    assert_eq!(client.applied_revision, Some(1));
    assert_eq!(
        client.restore_operation_id.as_deref(),
        Some("workspace-0-cas-b")
    );
    assert!(matches!(
        restore_client_target(&state, "claude", 1, Some("workspace-0-cas-a")).await,
        Err(AppError::Conflict(_))
    ));
    assert!(matches!(
        restore_client(&state, "claude", 1).await,
        Err(AppError::Conflict(_))
    ));
    assert_eq!(fs::read(get_claude_settings_path()).unwrap(), before);
    assert_eq!(db.get_current_provider("claude").unwrap(), current);
    restore_client_target(&state, "claude", 1, Some("workspace-0-cas-b"))
        .await
        .unwrap();
    assert_eq!(
        load_status(&db)
            .unwrap()
            .clients
            .into_iter()
            .find(|c| c.app_id == "claude")
            .unwrap()
            .restore_operation_id
            .as_deref(),
        None
    );
    assert_eq!(
        load_status(&db)
            .unwrap()
            .clients
            .into_iter()
            .find(|c| c.app_id == "claude")
            .unwrap()
            .model_id
            .as_deref(),
        Some("first")
    );
    let restored: Value =
        serde_json::from_slice(&fs::read(get_claude_settings_path()).unwrap()).unwrap();
    assert_eq!(restored["env"]["ANTHROPIC_MODEL"], "first");
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_epoch_rejects_retired_ids_retains_idempotency_and_accepts_fresh_ids() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let c = connection(&db, &base, Protocol::Messages);
    let selections = vec![Selection {
        app_id: "claude".into(),
        model_id: "model".into(),
        model_fallback_policy: None,
    }];
    let original = activate(
        &state,
        "workspace-0-retained".into(),
        c.id.clone(),
        1,
        selections.clone(),
    )
    .await
    .unwrap();
    assert_eq!(original.items[0].state, "succeeded");
    let mut doc = load(&db).unwrap();
    for n in 0..150 {
        let operation_id = format!("workspace-0-retired-{n}");
        doc.runs.push(ActivationRun {
            operation_id: operation_id.clone(),
            connection_id: c.id.clone(),
            revision: 1,
            state: "completed".into(),
            items: vec![],
        });
        doc.journals.push(Journal {
            operation_id,
            payload_hash: "fixture".into(),
            state: "completed".into(),
            created_at: "fixture".into(),
        });
    }
    save(&db, &doc).unwrap();
    let epoch = load_status(&db).unwrap().operation_epoch;
    assert_eq!(epoch, 1);
    let before = fs::read(get_claude_settings_path()).unwrap();
    assert!(activate(
        &state,
        "workspace-0-retired-0".into(),
        c.id.clone(),
        1,
        selections.clone()
    )
    .await
    .unwrap_err()
    .to_string()
    .contains("OPERATION_EXPIRED"));
    assert!(activate(
        &state,
        "workspace-0-never-executed".into(),
        c.id.clone(),
        1,
        selections.clone()
    )
    .await
    .unwrap_err()
    .to_string()
    .contains("OPERATION_EXPIRED"));
    let retained = activate(
        &state,
        "workspace-0-retained".into(),
        c.id.clone(),
        1,
        selections.clone(),
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::to_value(retained).unwrap(),
        serde_json::to_value(original).unwrap()
    );
    assert_eq!(fs::read(get_claude_settings_path()).unwrap(), before);
    let fresh = activate(
        &state,
        format!("workspace-{epoch}-fresh"),
        c.id,
        1,
        selections,
    )
    .await
    .unwrap();
    assert_eq!(fresh.items[0].state, "succeeded");
    let doc = load(&db).unwrap();
    assert!(doc.journals.len() <= 130);
    assert!(db
        .get_setting(DOC_KEY)
        .unwrap()
        .unwrap()
        .find("expired_operations")
        .is_none());
    restore_client_target(&state, "claude", 1, Some(&fresh.operation_id))
        .await
        .unwrap();
    assert_eq!(fs::read(get_claude_settings_path()).unwrap(), before);
    assert!(load(&db).unwrap().binding_backups.is_empty());
    server.abort();
}

#[test]
fn shell_operands_are_quoted_and_unsupported_clients_rejected() {
    assert_eq!(shell_quote("中 文;$(x)'"), "'中 文;$(x)'\"'\"''");
    assert!(launch_client("arbitrary-command", None, false).is_err());
}
