//! Publish only reasoning modes exercised through the actual Codex HTTP route.
use super::*;

pub(super) fn catalog_levels(reference: &serde_json::Map<String, Value>) -> Vec<&'static str> {
    let high_proven = reference
        .get("reasoningLevels")
        .and_then(Value::as_array)
        .is_some_and(|levels| levels.iter().any(|level| level.as_str() == Some("high")));
    if high_proven {
        vec!["none", "high"]
    } else {
        vec!["none"]
    }
}

pub(super) async fn verify_and_publish(
    state: &crate::store::AppState,
    c: &ConnectionRevision,
    selection: &Selection,
    projection: &Provider,
    owned: &mut [Snapshot],
) -> Result<String, AppError> {
    let db = &state.db;
    let proxy = db.get_proxy_config().await?;
    let native = ConnectionRevision {
        base_url: format!("http://127.0.0.1:{}", proxy.listen_port),
        api_key: "cc-switch-proxy".into(),
        protocol: Protocol::Responses,
        ..c.clone()
    };
    let (high_valid, code, _) =
        probe_impl::probe_connection_with_effort(&native, &selection.model_id, "high").await;

    // Probing awaits the network. Never adopt externally edited bytes as ours.
    ensure_owned_files(owned, "推理验证期间配置被外部修改，停止更新模型目录")?;
    publish_catalog(db, projection, high_valid, owned)?;
    ensure_owned_files(owned, "模型目录更新期间配置被外部修改，停止提交")?;
    record_catalog_generation(db, owned)?;
    Ok(if high_valid {
        "配置及文本路径通过；可选标准模式和已验证的 high 推理模式。真实客户端任务待执行".into()
    } else {
        format!(
            "配置及文本路径通过；high 未通过验证（{code}），已使用标准模式。真实客户端任务待执行"
        )
    })
}

fn ensure_owned_files(owned: &[Snapshot], message: &str) -> Result<(), AppError> {
    for snap in owned {
        if read_optional(Path::new(&snap.path))?
            .as_deref()
            .map(fingerprint)
            != snap.after_fingerprint
        {
            return Err(AppError::Conflict(message.into()));
        }
    }
    Ok(())
}

fn publish_catalog(
    db: &Database,
    projection: &Provider,
    high_valid: bool,
    owned: &mut [Snapshot],
) -> Result<(), AppError> {
    let mut proven = projection.clone();
    proven.settings_config["ccSwitchWorkspace"]["reasoningLevels"] = if high_valid {
        json!(["none", "high"])
    } else {
        json!(["none"])
    };
    db.save_provider("codex", &proven)?;
    let resolved = resolve_provider(db, "codex", proven)?;
    let config_path = crate::codex_config::get_codex_config_path();
    let config =
        fs::read_to_string(&config_path).map_err(|error| AppError::io(&config_path, error))?;
    let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(&resolved);
    let catalog = crate::codex_config::codex_model_catalog_from_settings(
        &resolved.settings_config,
        &config,
        profile,
    )?
    .ok_or_else(|| AppError::Config("工作台模型目录缺失".into()))?;
    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let snapshot = owned
        .iter_mut()
        .find(|snap| Path::new(&snap.path) == catalog_path)
        .ok_or_else(|| AppError::Config("工作台模型目录没有恢复快照".into()))?;
    let bytes = crate::config::write_json_file_with_contents(&catalog_path, &catalog)?;
    // Use the same deterministic writer as startup reprojection, and only claim
    // bytes this function wrote. In particular, do not claim refreshed auth.
    snapshot.after_fingerprint = Some(fingerprint(&bytes));
    Ok(())
}

fn record_catalog_generation(db: &Database, owned: &[Snapshot]) -> Result<(), AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    for snap in owned {
        if let Some(saved) = doc
            .snapshots
            .iter_mut()
            .find(|saved| saved.operation_id == snap.operation_id && saved.path == snap.path)
        {
            *saved = snap.clone();
        }
    }
    save(db, &doc)
}
