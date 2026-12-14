//! Coordinator-approved behavioral regression tests; no old assertions altered.
use super::*;
#[test]
fn unreferenced_connection_history_is_bounded() {
    let db = Database::memory().unwrap();
    let mut c = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "Company".into(),
            base_url: "https://example.invalid/v1".into(),
            api_key: Some("fixture".into()),
            protocol: Protocol::Messages,
        },
        None,
    )
    .unwrap();
    for _ in 0..70 {
        c = save_connection(
            &db,
            ConnectionDraft {
                id: Some(c.id.clone()),
                name: "Company".into(),
                base_url: "https://example.invalid/v1".into(),
                api_key: None,
                protocol: Protocol::Messages,
            },
            Some(c.revision),
        )
        .unwrap();
    }
    let doc = load(&db).unwrap();
    assert!(
        doc.connections[0].history.len() <= 16,
        "unused secrets must not accumulate forever"
    );
}

#[tokio::test]
#[serial_test::serial]
async fn retired_journal_ids_fail_closed_and_history_targets_remain_resolvable() {
    let home = tempfile::tempdir().unwrap();
    let old = std::env::var_os("CC_SWITCH_TEST_HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::settings::reload_settings().unwrap();
    let db = std::sync::Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut c = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "fixture".into(),
            base_url: "https://example.invalid".into(),
            api_key: Some("fixture".into()),
            protocol: Protocol::Messages,
        },
        None,
    )
    .unwrap();
    let projection = Provider::with_id(
        "retained-target".into(),
        "fixture".into(),
        json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":1,"modelId":"m"}}),
        None,
    );
    db.save_provider("claude", &projection).unwrap();
    db.set_current_provider("claude", "retained-target")
        .unwrap();
    for _ in 0..40 {
        c = save_connection(
            &db,
            ConnectionDraft {
                id: Some(c.id.clone()),
                name: "fixture".into(),
                base_url: "https://example.invalid".into(),
                api_key: None,
                protocol: Protocol::Messages,
            },
            Some(c.revision),
        )
        .unwrap();
    }
    assert!(db
        .get_provider_by_id("retained-target", "claude")
        .unwrap()
        .is_some());
    let mut doc = load(&db).unwrap();
    for n in 0..150 {
        doc.runs.push(ActivationRun {
            operation_id: format!("workspace-0-aged-{n}"),
            connection_id: c.id.clone(),
            revision: c.revision,
            state: "completed".into(),
            items: vec![],
        });
        doc.journals.push(Journal {
            operation_id: format!("workspace-0-aged-{n}"),
            payload_hash: "fixture".into(),
            state: "completed".into(),
            created_at: "fixture".into(),
        });
    }
    save(&db, &doc).unwrap();
    let doc = load(&db).unwrap();
    assert_eq!(doc.runs.len(), 128);
    assert_eq!(doc.journals.len(), 128);
    assert!(find_connection(&doc, &c.id, 1).is_ok());
    let result = activate(
        &state,
        "workspace-0-aged-0".into(),
        c.id.clone(),
        c.revision,
        vec![Selection {
            app_id: "claude".into(),
            model_id: "m".into(),
            model_fallback_policy: None,
        }],
    )
    .await;
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("OPERATION_EXPIRED"));
    match old {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    };
    crate::settings::reload_settings().unwrap();
}

#[test]
fn root_and_custom_endpoint_paths_are_not_duplicated() {
    assert_eq!(
        endpoint(
            &validate_base_url("https://example.invalid").unwrap(),
            "responses"
        ),
        "https://example.invalid/v1/responses"
    );
    assert_eq!(
        endpoint(
            &validate_base_url("https://example.invalid/company/v1").unwrap(),
            "chat/completions"
        ),
        "https://example.invalid/company/v1/chat/completions"
    );
    assert_eq!(
        endpoint(
            &validate_base_url("https://example.invalid/company").unwrap(),
            "models"
        ),
        "https://example.invalid/company/models"
    );
}
#[test]
fn resolved_provider_retains_ownership_for_keyless_storage() {
    let db = Database::memory().unwrap();
    let c = save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "Company".into(),
            base_url: "https://example.invalid/v1".into(),
            api_key: Some("fake-secret".into()),
            protocol: Protocol::Messages,
        },
        None,
    )
    .unwrap();
    let p = Provider::with_id(
        "owned".into(),
        "Owned".into(),
        json!({"ccSwitchWorkspace":{"connectionId":c.id,"revision":1,"modelId":"m"}}),
        None,
    );
    let resolved = resolve_provider(&db, "claude", p).unwrap();
    assert!(
        is_workspace_provider(&resolved),
        "resolution must not erase ownership"
    );
    assert!(!serde_json::to_string(&projection_for_storage(&resolved))
        .unwrap()
        .contains("fake-secret"));
}
