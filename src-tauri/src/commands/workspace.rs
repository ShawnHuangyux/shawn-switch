use crate::error::AppError;
use crate::services::workspace::*;
use crate::store::AppState;
use tauri::State;

#[tauri::command]
pub async fn workspace_status(state: State<'_, AppState>) -> Result<WorkspaceStatus, String> {
    let db = state.db.clone();
    let mut status = tauri::async_runtime::spawn_blocking(move || load_status(&db))
        .await
        .map_err(|_| "客户端检测未完成，请重试".to_string())?
        .map_err(String::from)?;
    reflect_gateway_runtime(&mut status, state.proxy_service.is_running().await);
    Ok(status)
}

#[tauri::command]
pub fn workspace_save_connection(
    state: State<'_, AppState>,
    draft: ConnectionDraft,
    #[allow(non_snake_case)] expectedRevision: Option<u64>,
) -> Result<ConnectionSummary, String> {
    save_connection(&state.db, draft, expectedRevision).map_err(Into::into)
}

#[tauri::command]
pub async fn workspace_models(
    state: State<'_, AppState>,
    connection_id: String,
    revision: u64,
) -> Result<ModelDiscovery, String> {
    discover_models(&state.db, &connection_id, revision)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn workspace_validate(
    state: State<'_, AppState>,
    connection_id: String,
    revision: u64,
    selections: Vec<Selection>,
) -> Result<Vec<ValidationResult>, String> {
    validate_selections(&state.db, &connection_id, revision, selections)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn workspace_activate(
    state: State<'_, AppState>,
    operation_id: String,
    connection_id: String,
    revision: u64,
    selections: Vec<Selection>,
) -> Result<ActivationRun, String> {
    activate(
        state.inner(),
        operation_id,
        connection_id,
        revision,
        selections,
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub fn workspace_run(
    state: State<'_, AppState>,
    operation_id: String,
) -> Result<Option<ActivationRun>, String> {
    get_run(&state.db, &operation_id).map_err(Into::into)
}

#[tauri::command]
pub fn workspace_cancel(
    state: State<'_, AppState>,
    operation_id: String,
) -> Result<Option<ActivationRun>, String> {
    cancel_run(&state.db, &operation_id).map_err(Into::into)
}

pub(crate) fn launch_with_gateway_check(
    db: &crate::database::Database,
    app_id: &str,
    gateway_running: bool,
    launch: impl FnOnce() -> Result<LaunchResult, String>,
) -> Result<LaunchResult, String> {
    if matches!(app_id, "codex" | "claude-desktop" | "hermes") && !gateway_running {
        let owned = db
            .get_current_provider(app_id)
            .map_err(String::from)?
            .map(|id| db.get_provider_by_id(&id, app_id))
            .transpose()
            .map_err(String::from)?
            .flatten()
            .is_some_and(|provider| is_workspace_provider(&provider));
        if owned {
            return Err("本地路由未运行，请重新应用客户端配置后再打开；不能确认模型已就绪".into());
        }
    }
    launch()
}

#[tauri::command]
pub async fn workspace_launch(
    state: State<'_, AppState>,
    app_id: String,
    workspace: Option<String>,
    restart: Option<bool>,
) -> Result<LaunchResult, String> {
    let gateway_running = state.proxy_service.is_running().await;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        launch_with_gateway_check(&db, &app_id, gateway_running, || {
            launch_client_and_record(&db, &app_id, workspace.as_deref(), restart.unwrap_or(false))
                .map_err(String::from)
        })
    })
    .await
    .map_err(|_| "客户端启动任务未完成，请重试".to_string())?
}

#[tauri::command]
pub async fn workspace_restore(
    state: State<'_, AppState>,
    app_id: String,
    expected_applied_revision: u64,
    expected_operation_id: Option<String>,
) -> Result<ClientStatus, String> {
    let result = match expected_operation_id.as_deref() {
        Some(target) => {
            restore_client_target(
                state.inner(),
                &app_id,
                expected_applied_revision,
                Some(target),
            )
            .await
        }
        None => restore_client(state.inner(), &app_id, expected_applied_revision).await,
    };
    result.map_err(Into::into)
}

#[tauri::command]
pub fn workspace_diagnostics(state: State<'_, AppState>) -> Result<String, String> {
    diagnostics(&state.db).map_err(Into::into)
}

#[allow(dead_code)]
fn _app_error_is_serializable(_: AppError) {}

#[tauri::command]
pub fn workspace_reliability(
    state: State<'_, AppState>,
    app_id: String,
    connection_id: String,
    applied_revision: u64,
    expected_operation_id: Option<String>,
) -> Result<WorkspaceReliability, String> {
    reliability(
        &state.db,
        &app_id,
        &connection_id,
        applied_revision,
        expected_operation_id.as_deref(),
    )
    .map_err(Into::into)
}
