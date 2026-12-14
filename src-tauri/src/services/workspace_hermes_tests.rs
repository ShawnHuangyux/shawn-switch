//! Hermes workspace binding, protocol routing and immutable fallback regressions.
use super::activation_tests::{connection, IsolatedHome};
use super::*;
use serial_test::serial;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

struct HermesHome {
    _home: IsolatedHome,
    previous: Option<std::ffi::OsString>,
}
impl HermesHome {
    fn new() -> Self {
        let home = IsolatedHome::new();
        let previous = std::env::var_os("HERMES_HOME");
        std::env::set_var("HERMES_HOME", get_home_dir().join(".hermes"));
        Self {
            _home: home,
            previous,
        }
    }
}
impl Drop for HermesHome {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var("HERMES_HOME", value),
            None => std::env::remove_var("HERMES_HOME"),
        }
    }
}

fn selection() -> Selection {
    Selection {
        app_id: "hermes".into(),
        model_id: "primary".into(),
        model_fallback_policy: Some(crate::provider::ModelFallbackPolicy {
            enabled: true,
            chains: vec![crate::provider::ModelFallbackChain {
                primary_model: "primary".into(),
                fallback_models: vec!["backup".into()],
            }],
        }),
    }
}

#[test]
#[serial]
fn review_hermes_launch_requires_its_bound_gateway_before_entering_the_launcher() {
    let _home = HermesHome::new();
    let db = Database::memory().unwrap();
    let connection = connection(&db, "https://example.invalid/v1", Protocol::Responses);
    let provider = Provider::with_id(
        "fixture-hermes".into(),
        "Fixture".into(),
        json!({"ccSwitchWorkspace":{"connectionId":connection.id,"revision":1,"modelId":"primary"}}),
        None,
    );
    db.save_provider("hermes", &provider).unwrap();
    db.set_current_provider("hermes", &provider.id).unwrap();
    let called = AtomicBool::new(false);
    let launch = || {
        called.store(true, Ordering::SeqCst);
        Ok(LaunchResult {
            app_id: "hermes".into(),
            launched: true,
            message: "fixture launch submitted".into(),
        })
    };
    let result = crate::commands::launch_with_gateway_check(&db, "hermes", false, launch);
    assert!(
        result.is_err(),
        "a bound Hermes session cannot be opened onto a stopped gateway"
    );
    assert!(!called.load(Ordering::SeqCst));
    assert!(
        crate::commands::launch_with_gateway_check(&db, "hermes", true, launch)
            .unwrap()
            .launched
    );
    assert!(called.load(Ordering::SeqCst));

    // Historical standalone Hermes entries do not claim the workspace gateway.
    called.store(false, Ordering::SeqCst);
    let standalone = Provider::with_id("standalone".into(), "Standalone".into(), json!({}), None);
    db.save_provider("hermes", &standalone).unwrap();
    db.set_current_provider("hermes", &standalone.id).unwrap();
    assert!(
        crate::commands::launch_with_gateway_check(&db, "hermes", false, launch)
            .unwrap()
            .launched
    );
    assert!(called.load(Ordering::SeqCst));
}

#[test]
#[serial]
fn review_hermes_relative_home_stays_pinned_when_launch_changes_project_directory() {
    let _home = HermesHome::new();
    let tool_directory = std::env::current_dir().unwrap();
    std::env::set_var("HERMES_HOME", "profiles/fixture-hermes");
    let expected = tool_directory.join("profiles/fixture-hermes");
    assert_eq!(
        crate::hermes_config::get_hermes_dir(),
        expected,
        "configuration paths must be absolute before the launcher changes directory"
    );
    let project = get_home_dir().join("project");
    let script = cli_launch_script("hermes", Path::new("/fixture/hermes"), &project).unwrap();
    assert!(script.contains(&format!(
        "HERMES_HOME={}",
        shell_quote(&expected.to_string_lossy())
    )));
    assert_eq!(
        paths_for("hermes").unwrap(),
        vec![expected.join("config.yaml")]
    );
}

#[test]
#[serial]
fn hermes_is_selectable_and_reports_missing_gateway() {
    let _home = HermesHome::new();
    let db = Database::memory().unwrap();
    assert!(check_selections(&[selection()]).is_ok());
    assert!(load_status(&db)
        .unwrap()
        .clients
        .iter()
        .any(|c| c.app_id == "hermes"));
    let mut status = load_status(&db).unwrap();
    let client = status
        .clients
        .iter_mut()
        .find(|c| c.app_id == "hermes")
        .unwrap();
    client.applied_revision = Some(1);
    client.state = "configured".into();
    reflect_gateway_runtime(&mut status, false);
    assert_eq!(
        status
            .clients
            .iter()
            .find(|c| c.app_id == "hermes")
            .unwrap()
            .state,
        "needs_repair"
    );
}

async fn exercise_hermes(protocol: Protocol) {
    use axum::{routing::post, Router};
    let _home = HermesHome::new();
    let rejected = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(Mutex::new(Vec::<String>::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let route = {
        let rejected = rejected.clone();
        let observed = observed.clone();
        post(
            move |uri: axum::http::Uri, axum::Json(body): axum::Json<Value>| {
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
                    let value = if uri.path().ends_with("/responses") {
                        json!({"id":"resp_fixture","object":"response","status":"completed","model":model,"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":format!("OK:{model}")}]}],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}})
                    } else if uri.path().ends_with("/messages") {
                        json!({"id":"msg_fixture","type":"message","role":"assistant","model":model,"content":[{"type":"text","text":format!("OK:{model}")}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}})
                    } else {
                        json!({"id":"chat_fixture","object":"chat.completion","model":model,"choices":[{"index":0,"message":{"role":"assistant","content":format!("OK:{model}")},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}})
                    };
                    (axum::http::StatusCode::OK, axum::Json(value))
                }
            },
        )
    };
    let router = Router::new()
        .route("/v1/messages", route.clone())
        .route("/v1/chat/completions", route.clone())
        .route("/v1/responses", route);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    let path = crate::hermes_config::get_hermes_config_path().unwrap();
    let original = b"# user configuration\nmodel:\n  default: old-model\nagent:\n  max_turns: 42\n";
    write_private(&path, original).unwrap();
    let c = connection(&db, &base, protocol);
    let run = activate(
        &state,
        "workspace-0-hermes-test".into(),
        c.id,
        1,
        vec![selection()],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    let prepared = fs::read_to_string(&path).unwrap();
    assert!(prepared.contains("max_turns: 42"));
    assert!(prepared.contains("primary"));
    assert!(prepared.contains("/hermes/v1"));
    assert!(
        !prepared.contains("fake-key"),
        "real upstream key must stay out of Hermes live config"
    );
    assert!(!db.get_proxy_config_for_app("hermes").await.unwrap().enabled);
    let provider_id = db.get_current_provider("hermes").unwrap().unwrap();
    let provider = db
        .get_provider_by_id(&provider_id, "hermes")
        .unwrap()
        .unwrap();
    assert!(
        crate::proxy::model_fallback::provider_supports_model_fallback(
            &crate::app_config::AppType::Hermes,
            &provider
        )
    );
    let config = db.get_proxy_config().await.unwrap();
    let token = db.get_setting("hermes_gateway_token").unwrap().unwrap();
    observed.lock().unwrap().clear();
    rejected.store(true, Ordering::Relaxed);
    let response = reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{}/hermes/v1/responses",
            config.listen_port
        ))
        .bearer_auth(token)
        .json(&json!({"model":"stale-client-model","input":"hello","stream":false}))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body = response.text().await.unwrap();
    assert!(status.is_success(), "{status}: {body}");
    assert!(body.contains("OK:backup"), "{body}");
    assert_eq!(*observed.lock().unwrap(), vec!["primary", "backup"]);
    assert_eq!(
        db.get_current_provider("hermes").unwrap(),
        Some(provider_id)
    );
    let owned_bytes = fs::read(&path).unwrap();
    write_private(&path, b"model: externally-modified\n").unwrap();
    assert!(matches!(
        restore_client_target(&state, "hermes", 1, Some(&run.operation_id)).await,
        Err(AppError::Conflict(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), b"model: externally-modified\n");
    write_private(&path, &owned_bytes).unwrap();
    restore_client_target(&state, "hermes", 1, Some(&run.operation_id))
        .await
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(policy_for_app(&db, "hermes").unwrap(), None);
    state.proxy_service.stop().await.unwrap();
    server.abort();
}

#[tokio::test]
#[serial]
async fn hermes_responses_binding_falls_back_and_restores() {
    exercise_hermes(Protocol::Responses).await;
}
#[tokio::test]
#[serial]
async fn hermes_chat_binding_falls_back_and_restores() {
    exercise_hermes(Protocol::Chat).await;
}
#[tokio::test]
#[serial]
async fn hermes_messages_binding_falls_back_and_restores() {
    exercise_hermes(Protocol::Messages).await;
}

#[tokio::test]
#[serial]
async fn hermes_failed_native_probe_restores_file_and_provider_pointer() {
    use axum::{routing::post, Router};
    use std::sync::atomic::AtomicUsize;
    let _home = HermesHome::new();
    let count = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let router = Router::new().route(
        "/v1/responses",
        post(move || {
            let count = count.clone();
            async move {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(json!({"id":"probe", "status":"completed", "output_text":"OK"})),
                    )
                } else {
                    (
                        axum::http::StatusCode::FORBIDDEN,
                        axum::Json(json!({"error":{"message":"gateway validation rejected"}})),
                    )
                }
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    let path = crate::hermes_config::get_hermes_config_path().unwrap();
    let original = b"model:\n  default: previous\n";
    write_private(&path, original).unwrap();
    let c = connection(&db, &base, Protocol::Responses);
    let selected = Selection {
        model_fallback_policy: None,
        ..selection()
    };
    let run = activate(
        &state,
        "workspace-0-hermes-rollback".into(),
        c.id,
        1,
        vec![selected],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "failed", "{run:?}");
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(db.get_current_provider("hermes").unwrap(), None);
    assert_eq!(
        crate::settings::get_current_provider(&crate::app_config::AppType::Hermes),
        None
    );
    assert!(!state.proxy_service.is_running().await);
    server.abort();
}

#[test]
#[serial]
fn hermes_terminal_launch_quotes_home_project_and_executable() {
    let _home = HermesHome::new();
    let script = cli_launch_script(
        "hermes",
        Path::new("/tools/a' b/hermes"),
        Path::new("/projects/x; $(bad)"),
    )
    .unwrap();
    assert!(script.starts_with("cd -- '/projects/x; $(bad)' && env HERMES_HOME="));
    assert!(script.ends_with("'/tools/a'\"'\"' b/hermes'"));
    assert!(script.contains(&shell_quote(
        &crate::hermes_config::get_hermes_dir().to_string_lossy()
    )));
}
