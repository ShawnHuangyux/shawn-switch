use super::*;
use axum::{routing::get, Router};

#[test]
fn pasted_connection_key_is_trimmed_and_embedded_control_characters_are_rejected() {
    let db = Database::memory().unwrap();
    let draft = ConnectionDraft {
        id: None,
        name: " Company ".into(),
        base_url: " https://example.invalid/v1 ".into(),
        api_key: Some(" fixture-key\r\n".into()),
        protocol: Protocol::Chat,
    };
    let saved = save_connection(&db, draft.clone(), None).unwrap();
    let revision = find_connection(&load(&db).unwrap(), &saved.id, saved.revision).unwrap();
    assert_eq!(revision.api_key, "fixture-key");
    let invalid = ConnectionDraft {
        api_key: Some("fixture\nkey".into()),
        ..draft
    };
    let error = save_connection(&db, invalid, None).unwrap_err().to_string();
    assert!(
        !error.contains("fixture"),
        "input errors must not echo credentials"
    );
}

#[tokio::test]
async fn messages_model_discovery_authenticates_and_reads_all_pages() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let router = Router::new().route("/v1/models", get(|headers: http::HeaderMap, axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>| async move {
        if headers.get("x-api-key").and_then(|v|v.to_str().ok()) != Some("fixture-key") || headers.get("anthropic-version").is_none() {
            return (http::StatusCode::UNAUTHORIZED, axum::Json(json!({"error":"missing authentication"})));
        }
        let body = if query.get("after_id").map(String::as_str) == Some("first") {
            json!({"data":[{"id":"second"}],"has_more":false})
        } else {
            json!({"data":[{"id":"first"}],"has_more":true,"last_id":"first"})
        };
        (http::StatusCode::OK, axum::Json(body))
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Database::memory().unwrap();
    let c = super::activation_tests::connection(&db, &base, Protocol::Messages);
    // Fixture connection helper uses fake-key, replace without changing its endpoint.
    let c = save_connection(
        &db,
        ConnectionDraft {
            id: Some(c.id),
            name: "Company".into(),
            base_url: base,
            api_key: Some("fixture-key".into()),
            protocol: Protocol::Messages,
        },
        Some(1),
    )
    .unwrap();
    let result = discover_models(&db, &c.id, c.revision).await.unwrap();
    assert_eq!(result.models, vec!["first", "second"]);
    server.abort();
}

#[tokio::test]
async fn model_discovery_does_not_silently_drop_models_after_first_hundred() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let router = Router::new().route("/v1/models", get(|| async {
        axum::Json(json!({"data":(0..150).map(|n|json!({"id":format!("model-{n}")})).collect::<Vec<_>>()}))
    }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Database::memory().unwrap();
    let c = super::activation_tests::connection(&db, &base, Protocol::Chat);
    let result = discover_models(&db, &c.id, c.revision).await.unwrap();
    assert_eq!(result.models.len(), 150);
    assert!(result.models.contains(&"model-149".to_owned()));
    server.abort();
}
