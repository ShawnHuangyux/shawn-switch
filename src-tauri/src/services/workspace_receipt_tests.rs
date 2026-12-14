use super::activation_tests::IsolatedHome;
use super::*;
use serial_test::serial;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
#[serial]
async fn fresh_validation_is_reused_but_final_proxy_path_is_still_verified() {
    let _home = IsolatedHome::new();
    let (state, c, calls, _, server) = receipt_fixture().await;
    let selection = receipt_selection("company-model");
    let validation = validate_selections(&state.db, &c.id, c.revision, vec![selection.clone()])
        .await
        .unwrap();
    assert!(validation[0].valid);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let run = activate(
        &state,
        "workspace-0-receipt".into(),
        c.id.clone(),
        c.revision,
        vec![selection],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "validate once, then exercise standard and high through the proxy; no duplicate direct preflight"
    );
    let observations = reliability(
        &state.db,
        "codex",
        &c.id,
        c.revision,
        Some("workspace-0-receipt"),
    )
    .unwrap();
    assert!(!observations.records.is_empty());
    let payload = serde_json::to_value(&observations).unwrap();
    let events = payload["events"]
        .as_array()
        .expect("IPC exposes routing events");
    assert_eq!(events.len(), observations.records.len());
    assert!(events.iter().all(|event| event["type"] == "request"
        && event["result"] == "primary_response"
        && event["responseModel"] == "company-model"
        && event["sent"] == 1));
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "reading did not send a request"
    );
    assert!(reliability(
        &state.db,
        "codex",
        &c.id,
        c.revision,
        Some("previous-operation")
    )
    .unwrap()
    .records
    .is_empty());
    assert!(observations
        .records
        .iter()
        .all(|r| r.kind == "primary" && r.to_model == "company-model"));
    assert!(reliability(&state.db, "codex", &c.id, c.revision + 1, None)
        .unwrap()
        .records
        .is_empty());
    assert!(reliability(
        &state.db,
        "claude",
        &c.id,
        c.revision,
        Some("workspace-0-receipt")
    )
    .unwrap()
    .records
    .is_empty());
    let app = crate::app_config::AppType::Codex;
    crate::settings::set_current_provider(&app, Some("missing-local-provider")).unwrap();
    let current = state.db.get_current_provider("codex").unwrap().unwrap();
    state.db.delete_provider("codex", &current).unwrap();
    let empty = reliability(
        &state.db,
        "codex",
        &c.id,
        c.revision,
        Some("workspace-0-receipt"),
    )
    .unwrap();
    assert!(empty.events.is_empty() && empty.records.is_empty());
    assert_eq!(
        crate::settings::get_current_provider(&app).as_deref(),
        Some("missing-local-provider"),
        "opening a read-only card must not repair the local settings file"
    );
    state.proxy_service.stop().await.unwrap();
    server.abort();
}

#[tokio::test]
#[serial]
async fn changing_selected_model_requires_a_new_preflight() {
    let _home = IsolatedHome::new();
    let (state, c, calls, _, server) = receipt_fixture().await;
    assert!(
        validate_selections(
            &state.db,
            &c.id,
            c.revision,
            vec![receipt_selection("old-model")]
        )
        .await
        .unwrap()[0]
            .valid
    );
    let run = activate(
        &state,
        "workspace-0-other-model".into(),
        c.id,
        c.revision,
        vec![receipt_selection("new-model")],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].state, "succeeded", "{run:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    state.proxy_service.stop().await.unwrap();
    server.abort();
}

#[tokio::test]
#[serial]
async fn failed_revalidation_revokes_previous_success() {
    let _home = IsolatedHome::new();
    let (state, c, calls, denied, server) = receipt_fixture().await;
    let selection = receipt_selection("company-model");
    assert!(
        validate_selections(&state.db, &c.id, c.revision, vec![selection.clone()])
            .await
            .unwrap()[0]
            .valid
    );
    denied.store(true, Ordering::SeqCst);
    assert!(
        !validate_selections(&state.db, &c.id, c.revision, vec![selection.clone()])
            .await
            .unwrap()[0]
            .valid
    );
    let run = activate(
        &state,
        "workspace-0-revoked".into(),
        c.id,
        c.revision,
        vec![selection],
    )
    .await
    .unwrap();
    assert_eq!(run.items[0].code, "KEY_REJECTED");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert!(load(&state.db).unwrap().binding_backups.is_empty());
    server.abort();
}

fn receipt_selection(model: &str) -> Selection {
    Selection {
        app_id: "codex".into(),
        model_id: model.into(),
        model_fallback_policy: None,
    }
}

async fn receipt_fixture() -> (
    crate::store::AppState,
    ConnectionSummary,
    Arc<AtomicUsize>,
    Arc<AtomicBool>,
    tokio::task::JoinHandle<()>,
) {
    use axum::{routing::post, Router};
    let calls = Arc::new(AtomicUsize::new(0));
    let denied = Arc::new(AtomicBool::new(false));
    let count = calls.clone();
    let reject = denied.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let router = Router::new().route("/v1/responses", post(move || {
        let count = count.clone(); let reject = reject.clone();
        async move {
            count.fetch_add(1, Ordering::SeqCst);
            if reject.load(Ordering::SeqCst) {
                (axum::http::StatusCode::UNAUTHORIZED, axum::Json(json!({"error":{"message":"denied"}})))
            } else {
                (axum::http::StatusCode::OK, axum::Json(json!({"id":"fixture","object":"response","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}]})))
            }
        }
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Arc::new(Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let mut proxy = db.get_proxy_config().await.unwrap();
    proxy.listen_port = 0;
    db.update_proxy_config(proxy).await.unwrap();
    let c = super::activation_tests::connection(&db, &base, Protocol::Responses);
    (state, c, calls, denied, server)
}
