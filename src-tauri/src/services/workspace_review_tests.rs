//! Review regressions: real SQL rollback and deterministic expiry.
use super::*;

#[test]
fn review_compaction_failure_keeps_projection_and_document() {
    let db = Database::memory().unwrap();
    let doc = WorkspaceDoc::default();
    db.set_setting(DOC_KEY, &serde_json::to_string(&doc).unwrap())
        .unwrap();
    let provider = Provider::with_id(
        "reclaim-me".into(),
        "fixture".into(),
        json!({"ccSwitchWorkspace":{"connectionId":"fixture","revision":1,"modelId":"m"}}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    let before = db.get_setting(DOC_KEY).unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TRIGGER fail_workspace_save BEFORE INSERT ON settings WHEN NEW.key = 'business_workspace_v1' BEGIN SELECT RAISE(ABORT, 'injected workspace save failure'); END;").unwrap();
    assert!(save(&db, &doc).is_err());
    assert_eq!(db.get_setting(DOC_KEY).unwrap(), before);
    let count: u64 = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM providers WHERE id='reclaim-me' AND app_type='claude'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        count, 1,
        "provider deletion must roll back with document failure"
    );
}

#[test]
fn review_compaction_advances_bounded_epoch_instead_of_bloom() {
    let db = Database::memory().unwrap();
    let mut doc = WorkspaceDoc::default();
    for n in 0..150 {
        let operation_id = format!("workspace-0-fixture-{n}");
        doc.journals.push(Journal {
            operation_id: operation_id.clone(),
            payload_hash: "fixture".into(),
            state: "completed".into(),
            created_at: "fixture".into(),
        });
        doc.runs.push(ActivationRun {
            operation_id,
            connection_id: "fixture".into(),
            revision: 1,
            state: "completed".into(),
            items: vec![],
        });
    }
    save(&db, &doc).unwrap();
    let persisted: Value =
        serde_json::from_str(&db.get_setting(DOC_KEY).unwrap().unwrap()).unwrap();
    assert!(
        persisted.get("expired_operations").is_none(),
        "permanent probabilistic tombstones must be removed"
    );
    assert_eq!(persisted["operation_epoch"], 1);
    assert_eq!(load(&db).unwrap().journals.len(), 128);
    // Saving the authoritative compacted view without new retirement does not
    // invalidate a freshly fetched epoch a second time.
    save(&db, &load(&db).unwrap()).unwrap();
    assert_eq!(load(&db).unwrap().operation_epoch, 1);
}

#[test]
fn review_legacy_bloom_migration_advances_epoch_once_and_removes_tombstones() {
    let db = Database::memory().unwrap();
    let mut value = serde_json::to_value(WorkspaceDoc::default()).unwrap();
    value["expired_operations"] = json!([255, 255]);
    db.set_setting(DOC_KEY, &value.to_string()).unwrap();
    assert_eq!(load(&db).unwrap().operation_epoch, 1);
    assert_eq!(load(&db).unwrap().operation_epoch, 1);
    save(&db, &load(&db).unwrap()).unwrap();
    assert_eq!(load(&db).unwrap().operation_epoch, 1);
    assert!(!db
        .get_setting(DOC_KEY)
        .unwrap()
        .unwrap()
        .contains("expired_operations"));
}
