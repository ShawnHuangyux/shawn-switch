//! Live company-connection probe (ignored by default).
//!
//! Run only with explicit credentials supplied through the environment:
//!   CCSWITCH_LIVE_BASE_URL   company gateway base URL (required)
//!   CCSWITCH_LIVE_MODEL      model id to bind (required)
//!   CCSWITCH_LIVE_PROTOCOL   messages | chat | responses (default messages)
//!   DSH_SECRET_CCSWITCH_LIVE_API_KEY   API key (required, never printed)
//!
//! Every write happens inside a throwaway `CC_SWITCH_TEST_HOME`, so the real
//! `~/.claude`, `~/.codex` and Claude Desktop profile are never touched.

use super::*;
use serial_test::serial;

struct IsolatedHome {
    _dir: tempfile::TempDir,
    previous: Option<std::ffi::OsString>,
}

impl IsolatedHome {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp home");
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings().expect("reload settings");
        Self {
            _dir: dir,
            previous,
        }
    }
}

impl Drop for IsolatedHome {
    fn drop(&mut self) {
        match &self.previous {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        };
        let _ = crate::settings::reload_settings();
    }
}

fn env_required(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => Some(v.trim().to_string()),
        _ => None,
    }
}

fn describe_file(label: &str, path: &std::path::Path, secret: &str) -> String {
    match std::fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            format!(
                "{label} existing=yes bytes={} sha256={} containsKey={} containsModelRef={}",
                bytes.len(),
                fingerprint(&bytes),
                text.contains(secret),
                text.contains("model") || text.contains("MODEL"),
            )
        }
        Err(e) => format!("{label} existing=no ({e})"),
    }
}

#[tokio::test]
#[serial]
#[ignore = "live company gateway probe; set CCSWITCH_LIVE_* env vars and run with --ignored"]
async fn live_company_connection_probe() {
    let Some(base_url) = env_required("CCSWITCH_LIVE_BASE_URL") else {
        println!("[live] SKIP reason=no_base_url");
        return;
    };
    let Some(model) = env_required("CCSWITCH_LIVE_MODEL") else {
        println!("[live] SKIP reason=no_model");
        return;
    };
    let Some(secret) = env_required("DSH_SECRET_CCSWITCH_LIVE_API_KEY") else {
        println!("[live] SKIP reason=no_secret");
        return;
    };
    let protocol = match env_required("CCSWITCH_LIVE_PROTOCOL").as_deref() {
        Some("chat") => Protocol::Chat,
        Some("responses") => Protocol::Responses,
        _ => Protocol::Messages,
    };

    let _home = IsolatedHome::new();
    let sandbox_home = crate::config::get_home_dir();
    println!(
        "[live] sandbox_home={} base_url={} model={} protocol={:?}",
        sandbox_home.display(),
        base_url,
        model,
        protocol
    );

    // Pre-seed existing client configs so restore can be checked byte-for-byte.
    let claude_path = crate::config::get_claude_settings_path();
    let claude_original = br#"{"theme":"dark","env":{"KEEP_ME":"1"}}"#.to_vec();
    write_private(&claude_path, &claude_original).expect("seed claude settings");
    let codex_path = crate::codex_config::get_codex_config_path();
    let codex_original = b"model = \"legacy-model\"\ntheme = \"dark\"\n".to_vec();
    write_private(&codex_path, &codex_original).expect("seed codex config");

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let state = crate::store::AppState::new(db.clone());

    let summary = match save_connection(
        &db,
        ConnectionDraft {
            id: None,
            name: "Company".into(),
            base_url: base_url.clone(),
            api_key: Some(secret.clone()),
            protocol: protocol.clone(),
        },
        None,
    ) {
        Ok(s) => {
            println!(
                "[live] step=save_connection result=ok id={} revision={} credentialConfigured={}",
                s.id, s.revision, s.credential_configured
            );
            s
        }
        Err(e) => {
            println!("[live] step=save_connection result=fail error={e}");
            return;
        }
    };

    match discover_models(&db, &summary.id, summary.revision).await {
        Ok(discovery) => println!(
            "[live] step=discover_models result=ok count={} first={:?} message={:?}",
            discovery.models.len(),
            discovery.models.first(),
            discovery.message
        ),
        Err(e) => println!("[live] step=discover_models result=fail error={e}"),
    }

    let selection = Selection {
        app_id: "claude".into(),
        model_id: model.clone(),
        model_fallback_policy: None,
    };
    match validate_selections(&db, &summary.id, summary.revision, vec![selection]).await {
        Ok(results) => {
            for r in results {
                println!(
                    "[live] step=validate app={} valid={} code={} message={}",
                    r.app_id, r.valid, r.code, r.message
                );
            }
        }
        Err(e) => println!("[live] step=validate result=fail error={e}"),
    }

    let selections: Vec<Selection> = ["claude", "codex", "claude-desktop"]
        .iter()
        .map(|app| Selection {
            app_id: (*app).into(),
            model_id: model.clone(),
            model_fallback_policy: None,
        })
        .collect();

    let operation_epoch = load_status(&db).map(|s| s.operation_epoch).unwrap_or(0);
    let run = match activate(
        &state,
        format!("workspace-{operation_epoch}-live-probe"),
        summary.id.clone(),
        summary.revision,
        selections,
    )
    .await
    {
        Ok(run) => {
            println!(
                "[live] step=activate state={} items={}",
                run.state,
                run.items.len()
            );
            for item in &run.items {
                println!(
                    "[live] activate.item app={} state={} code={} message={}",
                    item.app_id, item.state, item.code, item.message
                );
            }
            Some(run)
        }
        Err(e) => {
            println!("[live] step=activate result=fail error={e}");
            None
        }
    };

    println!(
        "[live] files claude: {}",
        describe_file("claude", &claude_path, &secret)
    );
    println!(
        "[live] files codex:  {}",
        describe_file("codex", &codex_path, &secret)
    );
    let codex_auth = crate::codex_config::get_codex_auth_path();
    println!(
        "[live] files codex_auth: {}",
        describe_file("codex_auth", &codex_auth, &secret)
    );
    match crate::claude_desktop_config::get_configuration_paths() {
        Ok(paths) => {
            for (index, path) in paths.iter().enumerate() {
                println!(
                    "[live] files desktop{index}: {}",
                    describe_file(&format!("desktop{index}"), path, &secret)
                );
            }
        }
        Err(e) => println!("[live] files desktop paths error={e}"),
    }

    if run.is_some() {
        let status = load_status(&db).expect("status");
        for app in ["claude", "codex", "claude-desktop"] {
            let entry = status.clients.iter().find(|c| c.app_id == app);
            let op = entry.and_then(|c| c.restore_operation_id.clone());
            match restore_client_target(&state, app, summary.revision, op.as_deref()).await {
                Ok(client) => println!(
                    "[live] step=restore app={} state={} message={:?}",
                    app, client.state, client.message
                ),
                Err(e) => println!("[live] step=restore app={app} result=fail error={e}"),
            }
        }
    }

    let claude_restored = std::fs::read(&claude_path).unwrap_or_default() == claude_original;
    let codex_restored = std::fs::read(&codex_path).unwrap_or_default() == codex_original;
    println!("[live] restored claude_byte_identical={claude_restored} codex_byte_identical={codex_restored}");
    println!("[live] DONE");
}
