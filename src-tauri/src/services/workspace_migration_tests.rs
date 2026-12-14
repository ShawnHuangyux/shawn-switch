//! Real legacy takeover migrations: success/restore and failed-validation rollback.
use super::activation_tests::{connection, fixture, IsolatedHome};
use super::*;
use serial_test::serial;
use std::sync::Arc;

async fn seed_legacy_takeover(db: &Database, state: &crate::store::AppState, app: &str) {
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let settings = if app == "claude" {
        json!({"env":{"ANTHROPIC_AUTH_TOKEN":"fake-legacy","ANTHROPIC_API_KEY":"fake-legacy","ANTHROPIC_BASE_URL":"https://legacy.invalid","ANTHROPIC_MODEL":"old-model"},"permissions":{"allow":["Read"]},"hooks":{"PostToolUse":[]}})
    } else {
        json!({"auth":{"OPENAI_API_KEY":"fake-legacy"},"config":"model = 'old-model'\nmodel_provider = 'legacy'\n[model_providers.legacy]\nname = 'Legacy'\nbase_url = 'https://legacy.invalid/v1'\nwire_api = 'responses'\n[projects.fixture]\ntrust_level = 'trusted'\n"})
    };
    let provider = Provider::with_id("legacy".into(), "Legacy".into(), settings.clone(), None);
    db.save_provider(app, &provider).unwrap();
    db.set_current_provider(app, &provider.id).unwrap();
    crate::settings::set_current_provider(&app_type(app).unwrap(), Some(&provider.id)).unwrap();
    if app == "claude" {
        write_private(
            &get_claude_settings_path(),
            &serde_json::to_vec_pretty(&settings).unwrap(),
        )
        .unwrap();
    } else {
        write_private(
            &crate::codex_config::get_codex_config_path(),
            settings["config"].as_str().unwrap().as_bytes(),
        )
        .unwrap();
        write_private(
            &crate::codex_config::get_codex_auth_path(),
            &serde_json::to_vec_pretty(&settings["auth"]).unwrap(),
        )
        .unwrap();
    }
    state
        .proxy_service
        .set_takeover_for_app(app, true)
        .await
        .unwrap();
    assert!(state.proxy_service.is_running().await);
    assert!(db.get_proxy_config_for_app(app).await.unwrap().enabled);
}

fn migration_selection(app: &str, keep_proxy: bool) -> Selection {
    Selection {
        app_id: app.into(),
        model_id: "company-model".into(),
        model_fallback_policy: keep_proxy.then(|| crate::provider::ModelFallbackPolicy {
            enabled: true,
            chains: vec![crate::provider::ModelFallbackChain {
                primary_model: "company-model".into(),
                fallback_models: vec!["company-backup".into()],
            }],
        }),
    }
}

fn live_bytes(app: &str) -> Vec<Option<Vec<u8>>> {
    paths_for(app)
        .unwrap()
        .iter()
        .map(|path| read_optional(path).unwrap())
        .collect()
}

#[test]
#[serial]
fn review_migration_snapshot_guard_rejects_external_edits_even_with_workspace_history() {
    let _home = IsolatedHome::new();
    let db = Database::memory().unwrap();
    let c = connection(&db, "https://example.invalid/v1", Protocol::Messages);
    let provider = Provider::with_id(
        "owned".into(),
        "Owned".into(),
        json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":1,"modelId":"model"}}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", &provider.id).unwrap();
    let path = get_claude_settings_path();
    write_private(&path, b"{\"env\":{}}").unwrap();
    let before = fs::read(&path).unwrap();
    let snap = Snapshot {
        operation_id: "fixture".into(),
        app_id: "claude".into(),
        path: path.display().to_string(),
        before_fingerprint: Some(fingerprint(&before)),
        before: Some(before),
        after_fingerprint: None,
    };
    let external = b"{\"env\":{},\"external\":true}";
    write_private(&path, external).unwrap();
    let mut doc = load(&db).unwrap();
    doc.snapshots.push(Snapshot {
        after_fingerprint: Some(fingerprint(external)),
        ..snap.clone()
    });
    db.set_setting(DOC_KEY, &serde_json::to_string(&doc).unwrap())
        .unwrap();
    assert_eq!(load(&db).unwrap().snapshots.len(), 1);
    assert!(matches!(
        verify_unchanged_snapshots(&[snap], "external edit"),
        Err(AppError::Conflict(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), external);
}

#[tokio::test]
#[serial]
async fn review_migration_real_takeover_succeeds_and_restores_legacy_bytes_and_backup() {
    let (base, server) = fixture().await;
    for (app, keep_proxy) in [("claude", false), ("claude", true), ("codex", false)] {
        let _home = IsolatedHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        seed_legacy_takeover(&db, &state, app).await;
        let before = live_bytes(app);
        let backup = db
            .get_live_backup(app)
            .await
            .unwrap()
            .unwrap()
            .original_config;
        let protocol = if app == "codex" {
            Protocol::Responses
        } else {
            Protocol::Messages
        };
        let c = connection(&db, &base, protocol);
        let run = activate(
            &state,
            "workspace-0-real-migration".into(),
            c.id,
            1,
            vec![migration_selection(app, keep_proxy)],
        )
        .await
        .unwrap();
        assert_eq!(
            run.items[0].state, "succeeded",
            "{app}, keep_proxy={keep_proxy}: {run:?}"
        );
        assert!(db
            .get_current_provider(app)
            .unwrap()
            .unwrap()
            .starts_with("workspace-"));
        assert_eq!(
            db.get_proxy_config_for_app(app).await.unwrap().enabled,
            app == "codex" || keep_proxy
        );
        if app == "claude" {
            let live: Value =
                serde_json::from_slice(&fs::read(get_claude_settings_path()).unwrap()).unwrap();
            assert_eq!(live["permissions"]["allow"], json!(["Read"]));
            assert_eq!(live["hooks"], json!({"PostToolUse":[]}));
            assert!(!serde_json::to_string(&live)
                .unwrap()
                .contains("legacy.invalid"));
            assert_ne!(live["env"]["ANTHROPIC_AUTH_TOKEN"], "fake-legacy");
            assert_ne!(live["env"]["ANTHROPIC_API_KEY"], "fake-legacy");
            if keep_proxy {
                let direct: Value = serde_json::from_str(
                    &db.get_live_backup(app)
                        .await
                        .unwrap()
                        .unwrap()
                        .original_config,
                )
                .unwrap();
                assert_eq!(direct["permissions"]["allow"], json!(["Read"]));
                assert_eq!(direct["hooks"], json!({"PostToolUse":[]}));
                assert!(!serde_json::to_string(&direct)
                    .unwrap()
                    .contains("legacy.invalid"));
            }
            let current = db.get_current_provider(app).unwrap().unwrap();
            let raw: String = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT settings_config FROM providers WHERE id=?1 AND app_type='claude'",
                    [current],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(
                !raw.contains("fake-key"),
                "provider persistence must remain keyless"
            );
        }
        restore_client_target(&state, app, 1, Some(&run.operation_id))
            .await
            .unwrap();
        assert_eq!(
            live_bytes(app),
            before,
            "{app}: restore exact legacy live bytes"
        );
        assert_eq!(
            db.get_current_provider(app).unwrap().as_deref(),
            Some("legacy")
        );
        assert_eq!(
            crate::settings::get_current_provider(&app_type(app).unwrap()).as_deref(),
            Some("legacy")
        );
        assert!(db.get_proxy_config_for_app(app).await.unwrap().enabled);
        assert!(state.proxy_service.is_running().await);
        assert_eq!(
            db.get_live_backup(app)
                .await
                .unwrap()
                .unwrap()
                .original_config,
            backup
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
async fn review_migration_final_probe_failure_compensates_real_legacy_takeover() {
    use axum::{routing::post, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let route = {
        let calls = calls.clone();
        post(move |axum::Json(body): axum::Json<Value>| {
            let calls = calls.clone();
            async move {
                if calls.fetch_add(1, Ordering::SeqCst) > 0 {
                    return (
                        axum::http::StatusCode::FORBIDDEN,
                        axum::Json(
                            json!({"error":{"message":"fixture final validation rejected"}}),
                        ),
                    );
                }
                let value = if body.get("input").is_some() {
                    json!({"id":"resp_fixture","object":"response","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}]})
                } else {
                    json!({"id":"msg_fixture","type":"message","role":"assistant","model":"company-model","content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}})
                };
                (axum::http::StatusCode::OK, axum::Json(value))
            }
        })
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/messages", route.clone())
                .route("/v1/responses", route),
        )
        .await
        .unwrap();
    });
    for (app, keep_proxy, was_running) in [
        ("claude", false, true),
        ("claude", true, true),
        ("codex", false, true),
        ("claude", true, false),
    ] {
        let _home = IsolatedHome::new();
        calls.store(0, Ordering::SeqCst);
        let db = Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        seed_legacy_takeover(&db, &state, app).await;
        if !was_running {
            state.proxy_service.stop().await.unwrap();
        }
        // Observe even a transient shutdown that a successful rebind would hide.
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TABLE stopped (flag INTEGER);
             CREATE TEMP TRIGGER record_stop AFTER UPDATE OF proxy_enabled ON proxy_config
             WHEN OLD.proxy_enabled = 1 AND NEW.proxy_enabled = 0
             BEGIN INSERT INTO stopped VALUES (1); END;",
            )
            .unwrap();
        let before = live_bytes(app);
        let backup = db
            .get_live_backup(app)
            .await
            .unwrap()
            .unwrap()
            .original_config;
        let protocol = if app == "codex" {
            Protocol::Responses
        } else {
            Protocol::Messages
        };
        let c = connection(&db, &base, protocol);
        let run = activate(
            &state,
            "workspace-0-real-migration-failed".into(),
            c.id,
            1,
            vec![migration_selection(app, keep_proxy)],
        )
        .await
        .unwrap();
        assert_eq!(run.items[0].state, "failed", "{app}: {run:?}");
        assert_eq!(
            run.state, "completed",
            "owned validation failure must fully compensate: {run:?}"
        );
        assert_eq!(
            live_bytes(app),
            before,
            "{app}: rollback exact legacy live bytes"
        );
        assert_eq!(
            db.get_current_provider(app).unwrap().as_deref(),
            Some("legacy")
        );
        assert_eq!(
            crate::settings::get_current_provider(&app_type(app).unwrap()).as_deref(),
            Some("legacy")
        );
        assert!(db.get_proxy_config_for_app(app).await.unwrap().enabled);
        let stops: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM stopped", [], |row| row.get(0))
            .unwrap();
        if was_running {
            assert_eq!(stops, 0, "{app}, keep_proxy={keep_proxy}: {run:?}");
        }
        assert_eq!(state.proxy_service.is_running().await, was_running);
        assert_eq!(
            db.get_live_backup(app)
                .await
                .unwrap()
                .unwrap()
                .original_config,
            backup
        );
        state
            .proxy_service
            .stop_with_restore_keep_state()
            .await
            .unwrap();
    }
    server.abort();
}
