use super::*;
use serde_json::json;

fn owned_provider_fixture(db: &Database) -> crate::provider::Provider {
    db.set_setting(
        "business_workspace_v1",
        &json!({"connections":[{
            "id":"test-connection","name":"Fixture","base_url":"https://example.invalid",
            "api_key":"fake-workspace-key","protocol":"messages","revision":1,"history":[]
        }]})
        .to_string(),
    )
    .unwrap();
    let provider = crate::provider::Provider::with_id(
        "owned-projection".into(),
        "Owned".into(),
        json!({"ccSwitchWorkspace":{"connectionId":"test-connection","revision":1,"modelId":"m"}}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    provider
}

fn ordinary_replacement() -> crate::provider::Provider {
    crate::provider::Provider::with_id(
        "owned-projection".into(),
        "Replacement".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":"https://example.invalid/v1","ANTHROPIC_AUTH_TOKEN":"fake-replacement-key","ANTHROPIC_MODEL":"replacement"}}),
        None,
    )
}

fn raw_owned_row(db: &Database) -> (String, String, bool, bool) {
    db.conn.lock().unwrap().query_row(
        "SELECT name, settings_config, is_current, in_failover_queue FROM providers WHERE id='owned-projection' AND app_type='claude'",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
    ).unwrap()
}

#[test]
fn owned_full_save_rejects_removed_marker_and_preserves_raw_row() {
    let db = Database::memory().unwrap();
    owned_provider_fixture(&db);
    db.set_current_provider("claude", "owned-projection")
        .unwrap();
    let before = raw_owned_row(&db);
    let result = db.save_provider("claude", &ordinary_replacement());
    assert!(
        result.is_err(),
        "ordinary save cannot remove stored ownership"
    );
    assert_eq!(raw_owned_row(&db), before);
}

struct SecurityTestHome {
    _dir: tempfile::TempDir,
    previous: Option<std::ffi::OsString>,
}

impl SecurityTestHome {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings().unwrap();
        Self {
            _dir: dir,
            previous,
        }
    }
}

impl Drop for SecurityTestHome {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        crate::settings::reload_settings().unwrap();
    }
}

fn ordinary_service_write_preserves_workspace_binding(add: bool) {
    let _home = SecurityTestHome::new();
    let db = std::sync::Arc::new(Database::memory().unwrap());
    owned_provider_fixture(&db);
    db.set_current_provider("claude", "owned-projection")
        .unwrap();
    let state = crate::store::AppState::new(db.clone());
    let live = crate::config::get_claude_settings_path();
    std::fs::create_dir_all(live.parent().unwrap()).unwrap();
    std::fs::write(
        &live,
        br#"{"env":{"ANTHROPIC_AUTH_TOKEN":"fake-live-key","ANTHROPIC_MODEL":"original"}}"#,
    )
    .unwrap();
    let before_live = std::fs::read(&live).unwrap();
    let before_row = raw_owned_row(&db);
    let result = if add {
        crate::services::ProviderService::add(
            &state,
            crate::app_config::AppType::Claude,
            ordinary_replacement(),
            true,
        )
    } else {
        crate::services::ProviderService::update(
            &state,
            crate::app_config::AppType::Claude,
            None,
            ordinary_replacement(),
        )
    };
    assert!(
        result.is_err(),
        "ordinary service must check stored workspace ownership"
    );
    assert!(result.unwrap_err().to_string().contains("公司连接工作台"));
    assert_eq!(raw_owned_row(&db), before_row);
    assert_eq!(std::fs::read(&live).unwrap(), before_live);
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("owned-projection")
    );
}

#[test]
#[serial_test::serial]
fn owned_service_update_rejects_removed_marker_before_live_write() {
    ordinary_service_write_preserves_workspace_binding(false);
}

#[test]
#[serial_test::serial]
fn owned_service_add_rejects_same_id_override() {
    ordinary_service_write_preserves_workspace_binding(true);
}

#[test]
fn owned_internal_save_retains_reference_and_redacts_resolved_credentials() {
    let db = Database::memory().unwrap();
    let owned = owned_provider_fixture(&db);
    let resolved = db.get_provider_by_id(&owned.id, "claude").unwrap().unwrap();
    assert_eq!(
        resolved.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "fake-workspace-key"
    );
    db.save_provider("claude", &resolved).unwrap();
    assert_eq!(raw_owned_row(&db).1, owned.settings_config.to_string());
    db.save_provider("claude", &owned).unwrap();
}
#[test]
fn owned_settings_updates_cannot_persist_resolved_keys_or_remove_ownership() {
    let db = Database::memory().unwrap();
    owned_provider_fixture(&db);
    db.update_provider_settings_config(
        "claude",
        "owned-projection",
        &json!({"env":{"ANTHROPIC_AUTH_TOKEN":"fake-leak"}}),
    )
    .unwrap();
    let conn = db.conn.lock().unwrap();
    let raw: String = conn
        .query_row(
            "SELECT settings_config FROM providers WHERE id='owned-projection'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!raw.contains("fake-leak"));
    assert!(raw.contains("ccSwitchWorkspace"));
}
#[test]
#[serial_test::serial]
#[cfg(unix)]
fn credential_database_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let old = std::env::var_os("CC_SWITCH_TEST_HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let _db = Database::init().unwrap();
    let path = crate::config::get_app_config_dir().join("cc-switch.db");
    assert_eq!(
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    match old {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    };
}
