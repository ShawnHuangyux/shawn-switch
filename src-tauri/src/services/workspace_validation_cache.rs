//! Short-lived proof for direct model validation. Applying still verifies the
//! actual local proxy path; this only avoids repeating the same direct request.
use super::*;

const VALIDATION_TTL_SECONDS: i64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ValidationReceipt {
    connection_id: String,
    revision: u64,
    selection_hash: String,
    checked_at: chrono::DateTime<Utc>,
}

fn selection_hash(selection: &Selection) -> String {
    fingerprint(&serde_json::to_vec(selection).expect("selection serialization"))
}

fn fresh(receipt: &ValidationReceipt, now: chrono::DateTime<Utc>) -> bool {
    let age = now.signed_duration_since(receipt.checked_at);
    age >= chrono::Duration::zero() && age < chrono::Duration::seconds(VALIDATION_TTL_SECONDS)
}

pub(super) fn remember_results(
    db: &Database,
    id: &str,
    revision: u64,
    selections: &[Selection],
    results: &[ValidationResult],
) -> Result<(), AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    if !doc
        .connections
        .iter()
        .any(|c| c.id == id && c.revision == revision)
    {
        return Err(AppError::Conflict("连接已更新，请刷新后重新验证".into()));
    }
    let now = Utc::now();
    for (selection, result) in selections.iter().zip(results) {
        let hash = selection_hash(selection);
        // A failed recheck must revoke an earlier success for the same binding.
        doc.validation_receipts.retain(|r| {
            fresh(r, now)
                && !(r.connection_id == id && r.revision == revision && r.selection_hash == hash)
        });
        if result.valid {
            doc.validation_receipts.push(ValidationReceipt {
                connection_id: id.into(),
                revision,
                selection_hash: hash,
                checked_at: chrono::DateTime::parse_from_rfc3339(&result.checked_at)
                    .map(|time| time.with_timezone(&Utc))
                    .unwrap_or(now),
            });
        }
    }
    if doc.validation_receipts.len() > 64 {
        doc.validation_receipts
            .drain(..doc.validation_receipts.len() - 64);
    }
    save(db, &doc)
}

pub(super) fn recently_validated(
    db: &Database,
    id: &str,
    revision: u64,
    selection: &Selection,
) -> Result<bool, AppError> {
    let doc = load(db)?;
    let hash = selection_hash(selection);
    let now = Utc::now();
    Ok(doc.validation_receipts.iter().any(|r| {
        r.connection_id == id && r.revision == revision && r.selection_hash == hash && fresh(r, now)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_age_rejects_expired_and_future_timestamps() {
        let now = Utc::now();
        for (seconds, expected) in [(0, true), (299, true), (300, false), (-1, false)] {
            let receipt = ValidationReceipt {
                connection_id: "fixture".into(),
                revision: 1,
                selection_hash: "hash".into(),
                checked_at: now - chrono::Duration::seconds(seconds),
            };
            assert_eq!(fresh(&receipt, now), expected, "age={seconds}");
        }
    }
}
