use super::*;
use serial_test::serial;

#[test]
fn unavailable_gateway_never_reports_a_bound_codex_as_ready() {
    let mut status = WorkspaceStatus {
        operation_epoch: 0,
        connections: vec![],
        runs: vec![],
        clients: vec![binding("codex"), binding("claude-desktop")],
    };
    reflect_gateway_runtime(&mut status, false);
    for client in status.clients {
        assert_eq!(client.state, "needs_repair", "{}", client.app_id);
    }
}

fn binding(app: &str) -> ClientStatus {
    ClientStatus {
        app_id: app.into(),
        installed: true,
        version: None,
        state: "restart_required".into(),
        model_id: Some("fixture-model".into()),
        model_fallback_policy: None,
        connection_id: Some("fixture-connection".into()),
        applied_revision: Some(1),
        restore_operation_id: Some("workspace-0-fixture-op".into()),
        message: Some("需要重新打开客户端".into()),
        actions: vec![],
    }
}

fn persist(db: &Database, client: ClientStatus) {
    let mut doc = load(db).unwrap();
    doc.clients = vec![client];
    save(db, &doc).unwrap();
}

fn launched(app: &str, success: bool) -> LaunchResult {
    LaunchResult {
        app_id: app.into(),
        launched: success,
        message: "启动请求已提交，请在客户端确认配置和真实回答".into(),
    }
}

#[test]
#[serial]
fn successful_current_generation_launch_clears_restart_for_cli_and_desktop() {
    let _home = activation_tests::IsolatedHome::new();
    let db = Database::memory().unwrap();
    for app in ["claude", "claude-desktop", "codex"] {
        let before = binding(app);
        persist(&db, before.clone());
        let result = launched(app, true);
        record_client_launch(&db, app, Some(&before), &result).unwrap();
        let saved = load(&db).unwrap().clients.remove(0);
        assert_eq!(saved.state, "configured", "{app}");
        assert_eq!(saved.message.as_deref(), Some(result.message.as_str()));
    }
}

#[test]
#[serial]
fn unsuccessful_launch_and_binding_changes_preserve_restart_state() {
    let _home = activation_tests::IsolatedHome::new();
    let db = Database::memory().unwrap();
    let before = binding("codex");
    persist(&db, before.clone());
    record_client_launch(&db, "codex", Some(&before), &launched("codex", false)).unwrap();
    assert_eq!(load(&db).unwrap().clients[0].message, before.message);

    for field in ["connection", "revision", "operation", "model"] {
        let mut newer = before.clone();
        match field {
            "connection" => newer.connection_id = Some("other-connection".into()),
            "revision" => newer.applied_revision = Some(2),
            "operation" => newer.restore_operation_id = Some("workspace-0-new-op".into()),
            "model" => newer.model_id = Some("other-model".into()),
            _ => unreachable!(),
        }
        persist(&db, newer.clone());
        record_client_launch(&db, "codex", Some(&before), &launched("codex", true)).unwrap();
        let saved = load(&db).unwrap().clients.remove(0);
        assert_eq!(saved.state, "restart_required", "{field}");
        assert_eq!(saved.message, newer.message, "{field}");
    }
}

#[test]
#[serial]
fn launch_does_not_mark_a_binding_needing_repair_as_configured() {
    let _home = activation_tests::IsolatedHome::new();
    let db = Database::memory().unwrap();
    let mut before = binding("codex");
    before.state = "needs_repair".into();
    persist(&db, before.clone());
    record_client_launch(&db, "codex", Some(&before), &launched("codex", true)).unwrap();
    let saved = load(&db).unwrap().clients.remove(0);
    assert_eq!(saved.state, "needs_repair");
    assert_eq!(saved.message, before.message);
}
