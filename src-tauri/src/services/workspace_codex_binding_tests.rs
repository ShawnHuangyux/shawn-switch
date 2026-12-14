//! Codex routing transitions and preflight failures against isolated live files.
use super::activation_tests::{connection, fixture, IsolatedHome};
use super::*;
use serial_test::serial;

#[test]
#[serial]
fn workspace_codex_catalog_contains_only_the_bound_model_for_every_protocol() {
    let _home = IsolatedHome::new();
    let db = Database::memory().unwrap();
    for protocol in [Protocol::Responses, Protocol::Chat, Protocol::Messages] {
        let c = connection(&db, "https://example.invalid/v1", protocol);
        let projection = Provider::with_id(
            "catalog-binding".into(),
            "Workspace".into(),
            json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":c.revision,"modelId":"company-model"}}),
            None,
        );
        let resolved = resolve_provider(&db, "codex", projection.clone()).unwrap();
        assert_eq!(
            resolved.settings_config["modelCatalog"]["models"],
            json!([{"model":"company-model","displayName":"company-model","reasoningLevels":["none"],"defaultReasoningLevel":"none"}]),
            "the desktop catalog must expose the binding, not the previous official model"
        );
        assert_eq!(
            projection_for_storage(&resolved).settings_config,
            projection.settings_config
        );
    }
}

#[tokio::test]
#[serial]
async fn workspace_codex_catalog_survives_reprojection_and_restores_previous_catalog() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let config_path = crate::codex_config::get_codex_config_path();
    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let original = b"model = 'gpt-6.1-sol'\nmodel_catalog_json = 'cc-switch-model-catalog.json'\n";
    let original_catalog = b"{\"models\":[{\"slug\":\"gpt-6.1-sol\"}]}\n";
    write_private(&config_path, original).unwrap();
    write_private(&catalog_path, original_catalog).unwrap();
    let c = connection(&db, &base, Protocol::Responses);
    let run = activate(
        &state,
        "workspace-0-desktop-catalog".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "company-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    // Exercise normal shutdown plus startup takeover, not its already-enabled no-op.
    for _ in 0..2 {
        state
            .proxy_service
            .stop_with_restore_keep_state()
            .await
            .unwrap();
        state
            .proxy_service
            .set_takeover_for_app("codex", true)
            .await
            .unwrap();
        let live: toml::Value = fs::read_to_string(&config_path).unwrap().parse().unwrap();
        assert!(
            live.get("model_catalog_json").is_some(),
            "binding must publish a catalog pointer"
        );
        let catalog: Value = serde_json::from_slice(&fs::read(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"].as_array().unwrap().len(), 1);
        assert_eq!(catalog["models"][0]["slug"], "company-model");
        assert_eq!(catalog["models"][0]["display_name"], "company-model");
        assert_eq!(live["model"].as_str(), Some("company-model"));
    }
    restore_client_target(&state, "codex", 1, Some(&run.operation_id))
        .await
        .unwrap();
    assert_eq!(fs::read(&config_path).unwrap(), original);
    assert_eq!(fs::read(&catalog_path).unwrap(), original_catalog);
    if state.proxy_service.is_running().await {
        state.proxy_service.stop().await.unwrap();
    }
    server.abort();
}

#[tokio::test]
#[serial]
async fn workspace_codex_replaces_custom_catalog_pointer_and_restores_original_files() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let config_path = crate::codex_config::get_codex_config_path();
    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let external_catalog_path = config_path.parent().unwrap().join("my-models.json");
    let original =
        b"# Personal catalog\nmodel = 'previous'\nmodel_catalog_json = 'my-models.json'\n";
    let external_catalog = b"{\"models\":[{\"slug\":\"previous\"}]}\n";
    let previous_managed_catalog = b"{\"models\":[]}\n";
    write_private(&config_path, original).unwrap();
    write_private(&external_catalog_path, external_catalog).unwrap();
    write_private(&catalog_path, previous_managed_catalog).unwrap();
    let c = connection(&db, &base, Protocol::Responses);
    let run = activate(
        &state,
        "workspace-0-custom-catalog".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "company-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    for restart in [false, true] {
        if restart {
            state
                .proxy_service
                .stop_with_restore_keep_state()
                .await
                .unwrap();
            state
                .proxy_service
                .set_takeover_for_app("codex", true)
                .await
                .unwrap();
        }
        let live: toml::Value = fs::read_to_string(&config_path).unwrap().parse().unwrap();
        assert_eq!(
            live["model_catalog_json"].as_str(),
            Some(crate::codex_config::CC_SWITCH_CODEX_MODEL_CATALOG_FILENAME),
            "workspace bindings must point the picker at their generated catalog"
        );
        let catalog: Value = serde_json::from_slice(&fs::read(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "company-model");
        assert_eq!(fs::read(&external_catalog_path).unwrap(), external_catalog);
    }
    restore_client_target(&state, "codex", 1, Some(&run.operation_id))
        .await
        .unwrap();
    assert_eq!(fs::read(&config_path).unwrap(), original);
    assert_eq!(fs::read(&catalog_path).unwrap(), previous_managed_catalog);
    assert_eq!(fs::read(&external_catalog_path).unwrap(), external_catalog);
    if state.proxy_service.is_running().await {
        state.proxy_service.stop().await.unwrap();
    }
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_codex_invalid_auth_fails_before_any_binding_or_file_mutation() {
    let (base, server) = fixture().await;
    for (auth, existing_config) in [
        (b"{invalid-json".as_slice(), None),
        (b"[]".as_slice(), Some("model = 'previous'\n")),
    ] {
        let _home = IsolatedHome::new();
        let db = std::sync::Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        let previous = Provider::with_id(
            "previous".into(),
            "Previous".into(),
            json!({"auth":{"OPENAI_API_KEY":"fake-previous"},"config":"model = 'previous'\n"}),
            None,
        );
        db.save_provider("codex", &previous).unwrap();
        db.set_current_provider("codex", &previous.id).unwrap();
        crate::settings::set_current_provider(&app_type("codex").unwrap(), Some(&previous.id))
            .unwrap();
        let auth_path = crate::codex_config::get_codex_auth_path();
        let config_path = crate::codex_config::get_codex_config_path();
        write_private(&auth_path, auth).unwrap();
        if let Some(config) = existing_config {
            write_private(&config_path, config.as_bytes()).unwrap();
        }
        let c = connection(&db, &base, Protocol::Responses);
        let run = activate(
            &state,
            "workspace-0-invalid-auth".into(),
            c.id,
            1,
            vec![Selection {
                app_id: "codex".into(),
                model_id: "company-model".into(),
                model_fallback_policy: None,
            }],
        )
        .await
        .unwrap();
        if state.proxy_service.is_running().await {
            state.proxy_service.stop().await.unwrap();
        }
        assert_eq!(run.items[0].state, "failed", "{run:?}");
        assert_eq!(
            read_optional(&config_path).unwrap(),
            existing_config.map(|v| v.as_bytes().to_vec()),
            "invalid auth must not create or rewrite config.toml"
        );
        assert_eq!(fs::read(&auth_path).unwrap(), auth);
        assert_eq!(
            db.get_current_provider("codex").unwrap().as_deref(),
            Some(previous.id.as_str())
        );
        assert_eq!(
            crate::settings::get_current_provider(&app_type("codex").unwrap()).as_deref(),
            Some(previous.id.as_str())
        );
        assert!(!db.get_proxy_config_for_app("codex").await.unwrap().enabled);
        assert_eq!(
            run.state, "completed",
            "preflight rejection must not create a recovery incident"
        );
        assert!(load(&db).unwrap().binding_backups.is_empty());
        assert_eq!(db.get_all_providers("codex").unwrap().len(), 1);
    }
    server.abort();
}

#[tokio::test]
#[serial]
async fn review_codex_legacy_native_binding_migrates_to_proxy_and_restores_exact_bytes() {
    let _home = IsolatedHome::new();
    let (base, server) = fixture().await;
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let c = connection(&db, &base, Protocol::Responses);
    let old = Provider::with_id(
        "old-native".into(),
        "Legacy workspace".into(),
        json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":1,"modelId":"old-model","modelFallbackPolicy":null}}),
        None,
    );
    db.save_provider("codex", &old).unwrap();
    db.set_current_provider("codex", &old.id).unwrap();
    crate::settings::set_current_provider(&app_type("codex").unwrap(), Some(&old.id)).unwrap();
    let config_path = crate::codex_config::get_codex_config_path();
    let auth_path = crate::codex_config::get_codex_auth_path();
    let original_config = format!(
        "model_provider = 'company_workspace'\nmodel = 'old-model'\n[model_providers.company_workspace]\nname = 'Company Workspace'\nbase_url = '{base}'\nwire_api = 'responses'\nrequires_openai_auth = true\n[projects.'fixture']\ntrust_level = 'trusted'\n"
    );
    let original_auth = b"{\"OPENAI_API_KEY\":\"fake-key\",\"metadata\":\"retain-exact-bytes\"}\n";
    write_private(&config_path, original_config.as_bytes()).unwrap();
    write_private(&auth_path, original_auth).unwrap();
    let mut doc = load(&db).unwrap();
    let mut client = inspect_client("codex");
    client.state = "configured".into();
    client.model_id = Some("old-model".into());
    client.connection_id = Some(c.id.clone());
    client.applied_revision = Some(1);
    doc.clients.push(client);
    save(&db, &doc).unwrap();
    let run = activate(
        &state,
        "workspace-0-migrate-native".into(),
        c.id,
        1,
        vec![Selection {
            app_id: "codex".into(),
            model_id: "new-model".into(),
            model_fallback_policy: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    assert!(state.proxy_service.is_running().await);
    assert!(db.get_proxy_config_for_app("codex").await.unwrap().enabled);
    let new_provider = db
        .get_provider_by_id(&db.get_current_provider("codex").unwrap().unwrap(), "codex")
        .unwrap()
        .unwrap();
    assert_eq!(
        new_provider.settings_config["ccSwitchWorkspace"]["codexProviderId"], "custom",
        "new bindings must pin their provider ID independently of legacy generations"
    );
    let live: toml::Value = fs::read_to_string(&config_path).unwrap().parse().unwrap();
    assert_eq!(live["model"].as_str(), Some("new-model"));
    assert!(live["model_providers"]["custom"]["base_url"]
        .as_str()
        .unwrap()
        .starts_with("http://127.0.0.1:"));
    assert_eq!(
        live["projects"]["fixture"]["trust_level"].as_str(),
        Some("trusted")
    );
    restore_client_target(&state, "codex", 1, Some(&run.operation_id))
        .await
        .unwrap();
    assert_eq!(fs::read(&config_path).unwrap(), original_config.as_bytes());
    assert_eq!(fs::read(&auth_path).unwrap(), original_auth);
    assert_eq!(
        db.get_current_provider("codex").unwrap().as_deref(),
        Some(old.id.as_str())
    );
    assert_eq!(
        crate::settings::get_current_provider(&app_type("codex").unwrap()).as_deref(),
        Some(old.id.as_str())
    );
    assert!(!db.get_proxy_config_for_app("codex").await.unwrap().enabled);
    if state.proxy_service.is_running().await {
        state.proxy_service.stop().await.unwrap();
    }
    server.abort();
}

#[test]
#[serial]
fn review_codex_projection_provider_id_is_immutable_across_upgrade() {
    let _home = IsolatedHome::new();
    let db = Database::memory().unwrap();
    let c = connection(&db, "https://example.invalid/v1", Protocol::Responses);
    let legacy = Provider::with_id(
        "old-generation".into(),
        "Old".into(),
        json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":1,"modelId":"old-model"}}),
        None,
    );
    let old = resolve_provider(&db, "codex", legacy.clone()).unwrap();
    let config: toml::Value = old.settings_config["config"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(config["model_provider"].as_str(), Some("company_workspace"));
    let mut custom = legacy.clone();
    custom.settings_config["ccSwitchWorkspace"]["codexProviderId"] = json!("custom");
    let new = resolve_provider(&db, "codex", custom).unwrap();
    let config: toml::Value = new.settings_config["config"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(config["model_provider"].as_str(), Some("custom"));
    let mut invalid = legacy;
    invalid.settings_config["ccSwitchWorkspace"]["codexProviderId"] = json!("custom\nmalformed=1");
    assert!(
        resolve_provider(&db, "codex", invalid).is_err(),
        "projection metadata is validated, never interpolated as TOML syntax"
    );
}
