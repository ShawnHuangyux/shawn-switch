//! Business workspace backend.  The document in the settings table is the
//! durable source of truth; provider rows only contain an immutable reference.
use crate::config::{get_claude_settings_path, get_home_dir};
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use url::Url;
use uuid::Uuid;

const DOC_KEY: &str = "business_workspace_v1";
static WORKSPACE_LOCK: Mutex<()> = Mutex::new(());
const LEGACY_CODEX_PROVIDER_ID: &str = "company_workspace";

#[path = "workspace_client_launch.rs"]
mod client_launch;

#[path = "workspace_discovery.rs"]
mod discovery_impl;

#[path = "workspace_probe.rs"]
mod probe_impl;

#[path = "workspace_validation_cache.rs"]
mod validation_cache;

#[path = "workspace_codex_effort.rs"]
mod codex_effort;

#[path = "workspace_platform.rs"]
mod platform;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    Messages,
    Chat,
    Responses,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionDraft {
    pub id: Option<String>,
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub protocol: Protocol,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSummary {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub revision: u64,
    pub credential_configured: bool,
    pub protocol: Protocol,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub app_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_fallback_policy: Option<crate::provider::ModelFallbackPolicy>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub app_id: String,
    pub installed: bool,
    pub version: Option<String>,
    pub state: String,
    pub model_id: Option<String>,
    #[serde(default)]
    pub model_fallback_policy: Option<crate::provider::ModelFallbackPolicy>,
    pub connection_id: Option<String>,
    pub applied_revision: Option<u64>,
    #[serde(default)]
    pub restore_operation_id: Option<String>,
    pub message: Option<String>,
    pub actions: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub operation_epoch: u64,
    pub connections: Vec<ConnectionSummary>,
    pub clients: Vec<ClientStatus>,
    pub runs: Vec<ActivationRun>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDiscovery {
    pub models: Vec<String>,
    pub message: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationResult {
    pub app_id: String,
    pub model_id: String,
    pub revision: u64,
    pub valid: bool,
    pub code: String,
    pub message: String,
    pub checked_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivationItem {
    pub app_id: String,
    pub state: String,
    pub code: String,
    pub message: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivationRun {
    pub operation_id: String,
    pub connection_id: String,
    pub revision: u64,
    pub state: String,
    pub items: Vec<ActivationItem>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    pub app_id: String,
    pub launched: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ConnectionRecord {
    id: String,
    name: String,
    base_url: String,
    api_key: String,
    protocol: Protocol,
    revision: u64,
    #[serde(default)]
    history: Vec<ConnectionRevision>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ConnectionRevision {
    revision: u64,
    base_url: String,
    api_key: String,
    protocol: Protocol,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct WorkspaceDoc {
    #[serde(default)]
    validation_receipts: Vec<validation_cache::ValidationReceipt>,
    #[serde(default)]
    connections: Vec<ConnectionRecord>,
    #[serde(default)]
    clients: Vec<ClientStatus>,
    #[serde(default)]
    runs: Vec<ActivationRun>,
    #[serde(default)]
    journals: Vec<Journal>,
    #[serde(default)]
    snapshots: Vec<Snapshot>,
    #[serde(default)]
    binding_backups: Vec<BindingBackup>,
    #[serde(default)]
    operation_epoch: u64,
    #[serde(default)]
    model_fallback_policies: HashMap<String, crate::provider::ModelFallbackPolicy>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BindingBackup {
    operation_id: String,
    app_id: String,
    previous_local: Option<String>,
    previous_db: Option<String>,
    previous_client: Option<ClientStatus>,
    #[serde(default)]
    live_backup: Option<String>,
    proxy_config: crate::proxy::types::AppProxyConfig,
    #[serde(default)]
    previous_model_fallback_policy: Option<crate::provider::ModelFallbackPolicy>,
    /// Only a fully verified binding may be used as a restore target.
    #[serde(default)]
    committed: bool,
    #[serde(default)]
    suspended: bool,
    #[serde(default)]
    suspended_files: Vec<Snapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Journal {
    operation_id: String,
    payload_hash: String,
    state: String,
    created_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Snapshot {
    operation_id: String,
    app_id: String,
    path: String,
    before: Option<Vec<u8>>,
    before_fingerprint: Option<String>,
    after_fingerprint: Option<String>,
}

impl ConnectionRecord {
    fn summary(&self) -> ConnectionSummary {
        ConnectionSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            revision: self.revision,
            credential_configured: !self.api_key.is_empty(),
            protocol: self.protocol.clone(),
        }
    }
    fn at_revision(&self, rev: u64) -> Option<ConnectionRevision> {
        if rev == self.revision {
            Some(ConnectionRevision {
                revision: rev,
                base_url: self.base_url.clone(),
                api_key: self.api_key.clone(),
                protocol: self.protocol.clone(),
            })
        } else {
            self.history.iter().find(|r| r.revision == rev).cloned()
        }
    }
}
fn load(db: &Database) -> Result<WorkspaceDoc, AppError> {
    let Some(raw) = db.get_setting(DOC_KEY)? else {
        return Ok(WorkspaceDoc::default());
    };
    let value: Value = serde_json::from_str(&raw).map_err(|e| AppError::Config(e.to_string()))?;
    let mut doc: WorkspaceDoc =
        serde_json::from_value(value.clone()).map_err(|e| AppError::Config(e.to_string()))?;
    // A legacy Bloom document cannot identify all retired IDs deterministically.
    // Move out of its namespace before accepting any unknown request. Retained
    // IDs still use the journal fast path; the next save drops the Bloom field.
    if value.get("expired_operations").is_some() {
        doc.operation_epoch = doc
            .operation_epoch
            .checked_add(1)
            .ok_or_else(|| AppError::Conflict("operation generation exhausted".into()))?;
    }
    Ok(doc)
}
fn save(db: &Database, doc: &WorkspaceDoc) -> Result<(), AppError> {
    let mut doc = doc.clone();
    let deletions = compact(db, &mut doc)?;
    let value = serde_json::to_string(&doc).map_err(|e| AppError::Config(e.to_string()))?;
    let mut conn = db.conn.lock()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::Database(e.to_string()))?;
    for (app, id) in deletions {
        tx.execute(
            "DELETE FROM providers WHERE app_type=?1 AND id=?2",
            rusqlite::params![app, id],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    }
    tx.execute(
        "INSERT OR REPLACE INTO settings (key,value) VALUES (?1,?2)",
        rusqlite::params![DOC_KEY, value],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    tx.commit().map_err(|e| AppError::Database(e.to_string()))
}

/// Retain recent audit records plus every live/recovery reference. Read raw
/// projections here: resolving a provider against the old persisted document
/// would miss the connection revision currently being saved.
fn compact(db: &Database, doc: &mut WorkspaceDoc) -> Result<Vec<(String, String)>, AppError> {
    use std::collections::HashSet;
    let mut deletions = Vec::new();
    let mut protected = HashSet::<(String, String)>::new();
    let mut revisions = HashSet::<(String, u64)>::new();
    for b in &doc.binding_backups {
        for id in [&b.previous_db, &b.previous_local].into_iter().flatten() {
            protected.insert((b.app_id.clone(), id.clone()));
        }
        if let Some(c) = &b.previous_client {
            if let (Some(id), Some(rev)) = (&c.connection_id, c.applied_revision) {
                revisions.insert((id.clone(), rev));
            }
        }
    }
    for c in &doc.clients {
        if let (Some(id), Some(rev)) = (&c.connection_id, c.applied_revision) {
            revisions.insert((id.clone(), rev));
        }
    }
    for app in ["claude", "codex", "claude-desktop", "hermes"] {
        if let Some(id) = crate::settings::get_current_provider(&app_type(app)?) {
            protected.insert((app.into(), id));
        }
    }
    let rows = {
        let conn = db.conn.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT app_type,id,settings_config,is_current,in_failover_queue FROM providers",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))?
    };
    for (app, id, config, current, queued) in rows {
        let value: Value = serde_json::from_str(&config).unwrap_or_default();
        let Some(reference) = value.get("ccSwitchWorkspace") else {
            continue;
        };
        // An unfinished operation's projection is evidence even when current
        // commit has not happened. Never reclaim it during compensation.
        let pending = doc
            .binding_backups
            .iter()
            .any(|b| !b.committed && b.app_id == app && id.ends_with(&b.operation_id));
        if current || queued || pending || protected.contains(&(app.clone(), id.clone())) {
            if let (Some(connection), Some(revision)) = (
                reference["connectionId"].as_str(),
                reference["revision"].as_u64(),
            ) {
                revisions.insert((connection.into(), revision));
            }
        } else {
            deletions.push((app, id));
        }
    }
    for run in doc
        .runs
        .iter()
        .filter(|r| matches!(r.state.as_str(), "running" | "needs_recovery"))
    {
        revisions.insert((run.connection_id.clone(), run.revision));
    }
    for c in &mut doc.connections {
        let keep_from = c.history.len().saturating_sub(16);
        let keep: HashSet<u64> = c.history[keep_from..].iter().map(|r| r.revision).collect();
        c.history.retain(|r| {
            keep.contains(&r.revision) || revisions.contains(&(c.id.clone(), r.revision))
        });
    }
    let mut operations: HashSet<String> = doc
        .binding_backups
        .iter()
        .map(|b| b.operation_id.clone())
        .collect();
    operations.extend(
        doc.runs
            .iter()
            .rev()
            .take(128)
            .map(|r| r.operation_id.clone()),
    );
    operations.extend(
        doc.runs
            .iter()
            .filter(|r| matches!(r.state.as_str(), "running" | "needs_recovery"))
            .map(|r| r.operation_id.clone()),
    );
    if doc
        .journals
        .iter()
        .any(|j| !operations.contains(&j.operation_id))
    {
        doc.operation_epoch = doc
            .operation_epoch
            .checked_add(1)
            .ok_or_else(|| AppError::Conflict("operation generation exhausted".into()))?;
    }
    doc.runs.retain(|r| operations.contains(&r.operation_id));
    doc.journals
        .retain(|j| operations.contains(&j.operation_id));
    let snapshot_operations: HashSet<_> = doc
        .binding_backups
        .iter()
        .map(|b| (b.operation_id.clone(), b.app_id.clone()))
        .collect();
    doc.snapshots
        .retain(|s| snapshot_operations.contains(&(s.operation_id.clone(), s.app_id.clone())));
    Ok(deletions)
}
pub fn validate_base_url(raw: &str) -> Result<Url, AppError> {
    let url = Url::parse(raw.trim())
        .map_err(|_| AppError::InvalidInput("baseUrl must be an absolute URL".into()))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(AppError::InvalidInput(
            "baseUrl must use http(s), contain no userinfo/query/fragment".into(),
        ));
    }
    Ok(url)
}
fn endpoint(base: &Url, suffix: &str) -> String {
    let mut u = base.clone();
    let mut path = u.path().trim_end_matches('/').to_string();
    if path.is_empty() {
        path.push_str("/v1");
    }
    path.push('/');
    path.push_str(suffix);
    u.set_path(&path);
    u.to_string()
}
fn fingerprint(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}
fn find_connection(doc: &WorkspaceDoc, id: &str, rev: u64) -> Result<ConnectionRevision, AppError> {
    doc.connections
        .iter()
        .find(|c| c.id == id)
        .and_then(|c| c.at_revision(rev))
        .ok_or_else(|| AppError::Conflict("connection revision is no longer available".into()))
}

pub use crate::proxy::model_observations::WorkspaceReliability;

/// Restrict observations to the selected applied binding and its immutable provider generation.
pub fn reliability(
    db: &Database,
    app: &str,
    connection: &str,
    revision: u64,
    expected_operation: Option<&str>,
) -> Result<WorkspaceReliability, AppError> {
    let app_kind = app_type(app)?;
    let doc = load(db)?;
    let bound = doc.clients.iter().find(|c| {
        c.app_id == app
            && c.connection_id.as_deref() == Some(connection)
            && c.applied_revision == Some(revision)
            && expected_operation.is_none_or(|op| c.restore_operation_id.as_deref() == Some(op))
    });
    let empty = WorkspaceReliability::default;
    let Some(bound) = bound else {
        return Ok(empty());
    };
    let Some(provider_id) = crate::settings::read_effective_current_provider(db, &app_kind)? else {
        return Ok(empty());
    };
    // The provider can change after the document snapshot was read. Compare its
    // entire generated identity, not just revision, before returning observations.
    if let Some(operation) = bound.restore_operation_id.as_deref() {
        if provider_id != format!("workspace-{connection}-{app}-{revision}-{operation}") {
            return Ok(empty());
        }
    }
    crate::proxy::model_observations::for_binding(app, &provider_id, connection, revision)
        .map_err(AppError::Config)
}

pub fn save_connection(
    db: &Database,
    draft: ConnectionDraft,
    expected: Option<u64>,
) -> Result<ConnectionSummary, AppError> {
    let draft = ConnectionDraft {
        name: draft.name.trim().to_owned(),
        base_url: draft.base_url.trim().to_owned(),
        api_key: draft.api_key.map(|key| key.trim().to_owned()),
        ..draft
    };
    if draft
        .api_key
        .as_deref()
        .is_some_and(|key| key.chars().any(|c| c.is_control() || c.is_whitespace()))
    {
        return Err(AppError::InvalidInput(
            "访问密钥包含内部空白或控制字符，请重新复制完整密钥".into(),
        ));
    }
    validate_base_url(&draft.base_url)?;
    if draft.name.trim().is_empty() {
        return Err(AppError::InvalidInput("name is required".into()));
    }
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    if let Some(id) = draft.id {
        let c = doc
            .connections
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| AppError::InvalidInput("connection not found".into()))?;
        if expected != Some(c.revision) {
            return Err(AppError::Conflict(
                "connection changed since it was read".into(),
            ));
        }
        let old = ConnectionRevision {
            revision: c.revision,
            base_url: c.base_url.clone(),
            api_key: c.api_key.clone(),
            protocol: c.protocol.clone(),
        };
        c.history.push(old);
        c.revision += 1;
        c.name = draft.name;
        c.base_url = draft.base_url;
        if let Some(key) = draft.api_key {
            if !key.is_empty() {
                c.api_key = key;
            }
        }
        c.protocol = draft.protocol;
        let result = c.summary();
        save(db, &doc)?;
        Ok(result)
    } else {
        if expected.is_some() {
            return Err(AppError::Conflict(
                "new connection cannot have an expected revision".into(),
            ));
        }
        let c = ConnectionRecord {
            id: Uuid::new_v4().to_string(),
            name: draft.name,
            base_url: draft.base_url,
            api_key: draft.api_key.unwrap_or_default(),
            protocol: draft.protocol,
            revision: 1,
            history: vec![],
        };
        let result = c.summary();
        doc.connections.push(c);
        save(db, &doc)?;
        Ok(result)
    }
}
pub fn recover_interrupted(db: &Database) -> Result<(), AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    for run in &mut doc.runs {
        if run.state == "running" {
            run.state = "needs_recovery".into();
        }
    }
    for journal in &mut doc.journals {
        if journal.state == "running" {
            journal.state = "needs_recovery".into();
        }
    }
    // Crash recovery is conservative: unknown partial bytes are never replaced
    // by an old snapshot. Retain evidence and expose repair instead of ready.
    if doc.runs.iter().any(|r| r.state == "needs_recovery") {
        for backup in &doc.binding_backups {
            if !doc.clients.iter().any(|c| c.app_id == backup.app_id) {
                let mut c = inspect_client(&backup.app_id);
                c.state = "needs_repair".into();
                c.actions.push("restore".into());
                c.message = Some("上次配置中断，未自动覆盖未知文件；请点击恢复此前配置，若文件已被外部修改则先处理冲突后重试".into());
                doc.clients.push(c);
            }
        }
        save(db, &doc)?;
    }
    Ok(())
}

fn restore_target<'a>(doc: &'a WorkspaceDoc, app: &str) -> Option<&'a BindingBackup> {
    doc.binding_backups
        .iter()
        .rev()
        .find(|b| {
            b.app_id == app
                && !b.committed
                && doc
                    .runs
                    .iter()
                    .any(|r| r.operation_id == b.operation_id && r.state == "needs_recovery")
        })
        .or_else(|| {
            doc.binding_backups
                .iter()
                .rev()
                .find(|b| b.app_id == app && b.committed)
        })
}

pub fn load_status(db: &Database) -> Result<WorkspaceStatus, AppError> {
    let doc = load(db)?;
    let clients = ["claude", "codex", "claude-desktop", "hermes"]
        .into_iter()
        .map(|app| {
            let detected = inspect_client(app);
            if let Some(saved) = doc.clients.iter().find(|c| c.app_id == app) {
                let mut saved = saved.clone();
                saved.model_fallback_policy = doc.model_fallback_policies.get(app).cloned();
                saved.installed = detected.installed;
                saved.version = detected.version;
                saved.restore_operation_id =
                    restore_target(&doc, app).map(|b| b.operation_id.clone());
                if !saved.installed {
                    saved.state = "not_installed".into();
                }
                if doc.binding_backups.iter().any(|b| {
                    b.app_id == app
                        && doc.runs.iter().any(|r| {
                            r.operation_id == b.operation_id && r.state == "needs_recovery"
                        })
                }) {
                    saved.state = "needs_repair".into();
                    saved.message = Some(
                        "存在未完成配置操作；请点击恢复此前配置，外部修改冲突时先处理冲突后重试"
                            .into(),
                    );
                }
                saved
            } else {
                let mut detected = detected;
                detected.model_fallback_policy = doc.model_fallback_policies.get(app).cloned();
                if db.get_current_provider(app).ok().flatten().is_some() {
                    detected.message = Some("现有独立连接保留；接入公司连接前会自动备份".into());
                }
                detected
            }
        })
        .collect();
    Ok(WorkspaceStatus {
        operation_epoch: doc.operation_epoch,
        connections: doc
            .connections
            .iter()
            .map(ConnectionRecord::summary)
            .collect(),
        clients,
        runs: doc.runs,
    })
}

pub fn reflect_gateway_runtime(status: &mut WorkspaceStatus, running: bool) {
    if !running {
        for client in &mut status.clients {
            if matches!(
                client.app_id.as_str(),
                "codex" | "claude-desktop" | "hermes"
            ) && client.applied_revision.is_some()
                && matches!(client.state.as_str(), "configured" | "restart_required")
            {
                client.state = "needs_repair".into();
                client.message = Some("本地网关未运行；请重新验证并配置，不代表模型已就绪".into());
            }
        }
    }
}

pub async fn discover_models(
    db: &Database,
    id: &str,
    rev: u64,
) -> Result<ModelDiscovery, AppError> {
    let c = {
        let doc = load(db)?;
        find_connection(&doc, id, rev)?
    };
    discovery_impl::discover(&c).await
}

pub async fn validate_selections(
    db: &Database,
    id: &str,
    rev: u64,
    selections: Vec<Selection>,
) -> Result<Vec<ValidationResult>, AppError> {
    check_selections(&selections)?;
    let c = find_connection(&load(db)?, id, rev)?;
    let mut out = Vec::new();
    let mut model_results = std::collections::HashMap::new();
    for s in &selections {
        let (valid, code, message) = if let Some(result) = model_results.get(&s.model_id) {
            Clone::clone(result)
        } else {
            let result = probe(&c, &s.model_id, None).await;
            model_results.insert(s.model_id.clone(), result.clone());
            result
        };
        out.push(ValidationResult {
            app_id: s.app_id.clone(),
            model_id: s.model_id.clone(),
            revision: rev,
            valid,
            code,
            message,
            checked_at: Utc::now().to_rfc3339(),
        });
    }
    validation_cache::remember_results(db, id, rev, &selections, &out)?;
    Ok(out)
}
fn check_selections(selections: &[Selection]) -> Result<(), AppError> {
    let mut ids = std::collections::HashSet::new();
    if selections.is_empty() || selections.len() > 4 {
        return Err(AppError::InvalidInput("请选择 1～4 个客户端".into()));
    }
    for s in selections {
        if let Some(policy) = &s.model_fallback_policy {
            policy.validate()?;
        }
        if !["claude", "codex", "claude-desktop", "hermes"].contains(&s.app_id.as_str())
            || !ids.insert(&s.app_id)
            || s.model_id.trim().is_empty()
            || s.model_id.len() > 256
            || s.model_id.chars().any(char::is_control)
        {
            return Err(AppError::InvalidInput("客户端或模型 ID 无效".into()));
        }
    }
    Ok(())
}
async fn probe(
    c: &ConnectionRevision,
    model: &str,
    local: Option<(&str, &str)>,
) -> (bool, String, String) {
    probe_impl::probe_connection(c, model, local).await
}

static ACTIVATION_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Shared live-client mutation boundary. Ordinary service callers (including
/// tray switching) fail fast instead of waiting under their per-app proxy lock.
/// Workspace awaits only an async mutex, never a std mutex across await.
pub(crate) static CLIENT_CONFIG_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub(crate) fn ordinary_config_guard() -> Result<tokio::sync::MutexGuard<'static, ()>, AppError> {
    CLIENT_CONFIG_LOCK
        .try_lock()
        .map_err(|_| AppError::Conflict("客户端配置操作正在进行，请完成后重试".into()))
}

pub async fn activate(
    state: &crate::store::AppState,
    operation_id: String,
    id: String,
    rev: u64,
    selections: Vec<Selection>,
) -> Result<ActivationRun, AppError> {
    check_selections(&selections)?;
    if operation_id.is_empty() || operation_id.len() > 128 {
        return Err(AppError::InvalidInput("operationId 无效".into()));
    }
    let _activation = ACTIVATION_LOCK.lock().await;
    let _client_config = CLIENT_CONFIG_LOCK.lock().await;
    let db = &state.db;
    let payload = fingerprint(
        serde_json::to_string(&(id.clone(), rev, &selections))
            .unwrap()
            .as_bytes(),
    );
    let c = {
        let _guard = WORKSPACE_LOCK.lock()?;
        let mut doc = load(db)?;
        if let Some(j) = doc.journals.iter().find(|j| j.operation_id == operation_id) {
            if j.payload_hash != payload {
                return Err(AppError::Conflict("同一操作 ID 不能用于不同配置".into()));
            }
            return doc
                .runs
                .into_iter()
                .find(|r| r.operation_id == operation_id)
                .ok_or_else(|| AppError::Conflict("操作需要恢复".into()));
        }
        let epoch = operation_id
            .strip_prefix("workspace-")
            .and_then(|s| s.split_once('-'))
            .and_then(|(epoch, nonce)| {
                if nonce.is_empty() {
                    None
                } else {
                    epoch.parse::<u64>().ok()
                }
            });
        if epoch != Some(doc.operation_epoch) {
            return Err(AppError::Conflict(
                "OPERATION_EXPIRED：操作记录已过保留期，请刷新状态并使用新的操作 ID".into(),
            ));
        }
        let connection = doc
            .connections
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| AppError::InvalidInput("连接不存在".into()))?;
        if connection.revision != rev {
            return Err(AppError::Conflict("连接已更新，请刷新再配置".into()));
        }
        let c = find_connection(&doc, &id, rev)?;
        doc.journals.push(Journal {
            operation_id: operation_id.clone(),
            payload_hash: payload,
            state: "running".into(),
            created_at: Utc::now().to_rfc3339(),
        });
        doc.runs.push(ActivationRun {
            operation_id: operation_id.clone(),
            connection_id: id.clone(),
            revision: rev,
            state: "running".into(),
            items: vec![],
        });
        save(db, &doc)?;
        c
    };
    for selection in selections {
        let cancelled = load(db)?
            .journals
            .iter()
            .any(|j| j.operation_id == operation_id && j.state == "cancelled");
        let item = if cancelled {
            ActivationItem {
                app_id: selection.app_id.clone(),
                state: "cancelled".into(),
                code: "CANCELLED".into(),
                message: "未开始项已取消；成功项保留".into(),
            }
        } else {
            let (valid, code, message) =
                if validation_cache::recently_validated(db, &id, rev, &selection)? {
                    (true, "VALID".into(), "使用最近验证结果".into())
                } else {
                    probe(&c, &selection.model_id, None).await
                };
            if !valid {
                ActivationItem {
                    app_id: selection.app_id.clone(),
                    state: "failed".into(),
                    code,
                    message,
                }
            } else {
                match apply_binding(state, &id, &c, &selection, &operation_id).await {
                    Ok(()) => ActivationItem {
                        app_id: selection.app_id.clone(),
                        state: "succeeded".into(),
                        code: "APPLIED".into(),
                        message: "配置与最终模型路径已验证；请打开客户端完成真实任务".into(),
                    },
                    Err(e) => ActivationItem {
                        app_id: selection.app_id.clone(),
                        state: "failed".into(),
                        code: if matches!(e, AppError::Conflict(_)) {
                            "CONFIG_CONFLICT"
                        } else {
                            "ACTIVATION_FAILED"
                        }
                        .into(),
                        message: safe_error(&e, &c.api_key),
                    },
                }
            }
        };
        let _guard = WORKSPACE_LOCK.lock()?;
        let mut doc = load(db)?;
        doc.runs
            .iter_mut()
            .find(|r| r.operation_id == operation_id)
            .unwrap()
            .items
            .push(item);
        save(db, &doc)?;
    }
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    let cancelled = doc
        .journals
        .iter()
        .any(|j| j.operation_id == operation_id && j.state == "cancelled");
    let run = doc
        .runs
        .iter_mut()
        .find(|r| r.operation_id == operation_id)
        .unwrap();
    if run.state != "needs_recovery" {
        run.state = if cancelled { "cancelled" } else { "completed" }.into();
    }
    let result = run.clone();
    doc.journals
        .iter_mut()
        .find(|j| j.operation_id == operation_id)
        .unwrap()
        .state = result.state.clone();
    save(db, &doc)?;
    Ok(result)
}
fn mark_recovery(db: &Database, operation: &str, app: &str) -> Result<(), AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    if let Some(run) = doc.runs.iter_mut().find(|r| r.operation_id == operation) {
        run.state = "needs_recovery".into();
    }
    if let Some(j) = doc
        .journals
        .iter_mut()
        .find(|j| j.operation_id == operation)
    {
        j.state = "needs_recovery".into();
    }
    if let Some(client) = doc.clients.iter_mut().find(|c| c.app_id == app) {
        client.state = "needs_repair".into();
        client.message = Some("配置操作中断，需要恢复；未覆盖未知文件".into());
    }
    save(db, &doc)
}

fn safe_error(e: &AppError, key: &str) -> String {
    let message = e.to_string();
    if key.is_empty() {
        message
    } else {
        message.replace(key, "[REDACTED]")
    }
}
fn app_type(app: &str) -> Result<crate::app_config::AppType, AppError> {
    match app {
        "claude" => Ok(crate::app_config::AppType::Claude),
        "codex" => Ok(crate::app_config::AppType::Codex),
        "claude-desktop" => Ok(crate::app_config::AppType::ClaudeDesktop),
        "hermes" => Ok(crate::app_config::AppType::Hermes),
        _ => Err(AppError::InvalidInput("客户端无效".into())),
    }
}
fn paths_for(app: &str) -> Result<Vec<PathBuf>, AppError> {
    match app {
        "claude" => Ok(vec![get_claude_settings_path()]),
        "codex" => Ok(vec![
            crate::codex_config::get_codex_config_path(),
            crate::codex_config::get_codex_auth_path(),
            crate::codex_config::get_codex_model_catalog_path(),
        ]),
        "claude-desktop" => crate::claude_desktop_config::get_configuration_paths(),
        "hermes" => Ok(vec![crate::hermes_config::get_hermes_config_path()?]),
        _ => Err(AppError::InvalidInput("客户端无效".into())),
    }
}
fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    match fs::read(path) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::io(path, e)),
    }
}
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Config("文件路径无效".into()))?;
    fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| AppError::io(parent, e))?;
    use std::io::Write;
    temp.write_all(bytes).map_err(|e| AppError::io(path, e))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| AppError::io(path, e))?;
    temp.persist(path)
        .map_err(|e| AppError::io(path, e.error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
}

fn verify_unchanged_snapshots(snaps: &[Snapshot], message: &str) -> Result<(), AppError> {
    for snap in snaps {
        if read_optional(Path::new(&snap.path))?
            .as_deref()
            .map(fingerprint)
            != snap.before_fingerprint
        {
            return Err(AppError::Conflict(message.into()));
        }
    }
    Ok(())
}

fn with_claude_local_preferences(original: &Value, prepared: &Value) -> Result<Value, AppError> {
    let mut merged = prepared.clone();
    let root = merged
        .as_object_mut()
        .ok_or_else(|| AppError::Config("Claude 配置不是对象".into()))?;
    let original = original
        .as_object()
        .ok_or_else(|| AppError::Config("原有 Claude 配置不是对象".into()))?;
    for (key, value) in original {
        // Credentials, transport selection and model routing belong to the new
        // provider. Preserve user preferences/hooks, never the old environment.
        if !matches!(
            key.as_str(),
            "env"
                | "model"
                | "apiKeyHelper"
                | "forceLoginMethod"
                | "forceLoginOrgUUID"
                | "awsAuthRefresh"
                | "awsCredentialExport"
                | "ccSwitchWorkspace"
        ) {
            root.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    Ok(merged)
}

async fn preserve_claude_migration_preferences(
    db: &Database,
    snaps: &[Snapshot],
    needs_proxy: bool,
) -> Result<(), AppError> {
    let Some(before) = snaps.first().and_then(|snap| snap.before.as_deref()) else {
        return Ok(());
    };
    let original: Value = serde_json::from_slice(before)
        .map_err(|_| AppError::Config("原有 Claude 配置损坏".into()))?;
    if needs_proxy {
        if let Some(backup) = db.get_live_backup("claude").await? {
            let prepared: Value = serde_json::from_str(&backup.original_config)
                .map_err(|_| AppError::Config("Claude 接管备份损坏".into()))?;
            let merged = with_claude_local_preferences(&original, &prepared)?;
            db.save_live_backup("claude", &serde_json::to_string(&merged).unwrap())
                .await?;
        }
    }
    // Read/write after DB awaits, then immediately capture owned fingerprints.
    let path = get_claude_settings_path();
    let prepared: Value =
        serde_json::from_slice(&fs::read(&path).map_err(|e| AppError::io(&path, e))?)
            .map_err(|_| AppError::Config("Claude 配置损坏".into()))?;
    let merged = with_claude_local_preferences(&original, &prepared)?;
    write_private(&path, &serde_json::to_vec_pretty(&merged).unwrap())
}

async fn apply_binding(
    state: &crate::store::AppState,
    id: &str,
    c: &ConnectionRevision,
    s: &Selection,
    operation: &str,
) -> Result<(), AppError> {
    let db = &state.db;
    let app = app_type(&s.app_id)?;
    let detected = inspect_client(&s.app_id);
    if !detected.installed && !cfg!(test) {
        return Err(AppError::InvalidInput(
            "CLIENT_NOT_INSTALLED：请先安装所选客户端".into(),
        ));
    }
    let paths = paths_for(&s.app_id)?;
    let snaps: Vec<Snapshot> = paths
        .iter()
        .map(|path| {
            let before = read_optional(path)?;
            Ok(Snapshot {
                operation_id: operation.into(),
                app_id: s.app_id.clone(),
                path: path.display().to_string(),
                before_fingerprint: before.as_deref().map(fingerprint),
                before,
                after_fingerprint: None,
            })
        })
        .collect::<Result<_, AppError>>()?;
    // Validate existing Codex documents before changing current-provider
    // pointers or enabling the shared proxy. A malformed existing file must
    // fail closed without needing compensating mutations.
    if s.app_id == "codex" {
        if let Some(existing) = read_optional(&crate::codex_config::get_codex_config_path())? {
            std::str::from_utf8(&existing)
                .map_err(|_| AppError::Config("现有 Codex 配置不是有效 UTF-8，未覆盖".into()))?
                .parse::<toml::Value>()
                .map_err(|_| AppError::Config("现有 Codex 配置损坏，未覆盖".into()))?;
        }
        if let Some(existing) = read_optional(&crate::codex_config::get_codex_auth_path())? {
            let auth: Value = serde_json::from_slice(&existing)
                .map_err(|_| AppError::Config("现有 Codex 认证文件损坏，未覆盖".into()))?;
            if !auth.is_object() {
                return Err(AppError::Config(
                    "现有 Codex 认证文件不是对象，未覆盖".into(),
                ));
            }
        }
    }
    let old_local = crate::settings::get_current_provider(&app);
    let old_db = db.get_current_provider(&s.app_id)?;
    let proxy_config = db.get_proxy_config_for_app(&s.app_id).await?;
    let old_backup = db.get_live_backup(&s.app_id).await?;
    let previous_model_fallback_policy = load(db)?.model_fallback_policies.get(&s.app_id).cloned();
    // Keep an existing CLI takeover intact through preparation. Hot switching
    // owns the provider/live transition; disabling here would restore different
    // bytes before the second snapshot check and strand a legacy migration.
    let reuse_takeover = proxy_config.enabled && app.supports_local_proxy();
    let previous_client = load(db)?.clients.into_iter().find(|x| x.app_id == s.app_id);
    {
        let _guard = WORKSPACE_LOCK.lock()?;
        let mut doc = load(db)?;
        doc.snapshots.extend(snaps.clone());
        doc.binding_backups.push(BindingBackup {
            operation_id: operation.into(),
            app_id: s.app_id.clone(),
            previous_local: old_local.clone(),
            previous_db: old_db.clone(),
            previous_client,
            live_backup: old_backup.as_ref().map(|b| b.original_config.clone()),
            proxy_config: proxy_config.clone(),
            previous_model_fallback_policy,
            committed: false,
            suspended: false,
            suspended_files: Vec::new(),
        });
        save(db, &doc)?;
    }
    // Revision identifies the connection payload; operation identifies this
    // immutable binding generation, including model and client selection.
    let provider_id = format!(
        "workspace-{id}-{}-{revision}-{operation}",
        s.app_id,
        revision = c.revision,
        operation = operation
    );
    let mut reference = json!({"connectionId":id,"revision":c.revision,"modelId":s.model_id,"modelFallbackPolicy":s.model_fallback_policy});
    if s.app_id == "codex" {
        reference["codexProviderId"] =
            json!(crate::codex_config::CC_SWITCH_CODEX_MODEL_PROVIDER_ID);
    }
    let projection = Provider::with_id(
        provider_id.clone(),
        "公司模型服务".into(),
        json!({"ccSwitchWorkspace":reference}),
        None,
    );
    let provider = resolve_provider(db, &s.app_id, projection.clone())?;
    // A workspace-owned Codex binding must always pass through CC Switch's
    // local router. Even when the company endpoint speaks native Responses,
    // ChatGPT/Codex desktop can keep its own official/legacy session route;
    // direct live config would therefore let the advanced-page model win.
    // The local router resolves the workspace projection and its Grok/model
    // policy consistently for both CLI and desktop clients.
    let needs_proxy = s.app_id == "hermes"
        || s.app_id == "claude-desktop"
        || s.app_id == "codex"
        || s.model_fallback_policy
            .as_ref()
            .is_some_and(crate::provider::ModelFallbackPolicy::is_effective)
        || (s.app_id == "claude" && !matches!(c.protocol, Protocol::Messages));
    let was_running = state.proxy_service.is_running().await;
    let mut owned_after: Vec<Snapshot> = vec![];
    let mut reasoning_message = None;
    let result = async {
        // Compare immediately before mutation. Existing unsupported/invalid files
        // are errors, never silently replaced as empty documents.
        verify_unchanged_snapshots(&snaps, "配置已被其他程序修改")?;
        if proxy_config.enabled && !reuse_takeover {
            state
                .proxy_service
                .set_takeover_for_app(&s.app_id, false)
                .await
                .map_err(AppError::Message)?;
        }
        if needs_proxy {
            state
                .proxy_service
                .start()
                .await
                .map_err(AppError::Message)?;
        }
        // Preparation may await. Re-read immediately before mutation: the
        // pre-await fingerprint does not grant ownership of intervening bytes.
        verify_unchanged_snapshots(&snaps, "配置在服务准备期间被其他程序修改")?;
        db.save_provider(&s.app_id, &projection)?;
        if reuse_takeover {
            state
                .proxy_service
                .hot_switch_provider(&s.app_id, &provider_id)
                .await
                .map_err(AppError::Message)?;
            if !needs_proxy {
                // The hot switch prepared the new provider's direct backup.
                // Restore that generation only after migration ownership checks.
                state
                    .proxy_service
                    .release_takeover_for_migration(&s.app_id)
                    .await
                    .map_err(AppError::Message)?;
            }
        } else {
            crate::settings::set_current_provider(&app, Some(&provider_id))?;
            db.set_current_provider(&s.app_id, &provider_id)?;
        }
        if needs_proxy && !matches!(s.app_id.as_str(), "claude-desktop" | "hermes") {
            if s.app_id == "claude" && !get_claude_settings_path().exists() {
                write_private(
                    &get_claude_settings_path(),
                    &serde_json::to_vec_pretty(&json!({"env":provider.settings_config["env"]}))
                        .unwrap(),
                )?;
            }
            if s.app_id == "codex" && !crate::codex_config::get_codex_config_path().exists() {
                write_private(
                    &crate::codex_config::get_codex_config_path(),
                    provider.settings_config["config"]
                        .as_str()
                        .unwrap()
                        .as_bytes(),
                )?;
            }
            if s.app_id == "codex" && !crate::codex_config::get_codex_auth_path().exists() {
                write_private(
                    &crate::codex_config::get_codex_auth_path(),
                    &serde_json::to_vec_pretty(&provider.settings_config["auth"]).unwrap(),
                )?;
            }
            state
                .proxy_service
                .set_takeover_for_app(&s.app_id, true)
                .await
                .map_err(AppError::Message)?;
        } else if s.app_id == "hermes" {
            let config = db.get_proxy_config().await?;
            let token = crate::hermes_config::gateway_token(db)?;
            let base = format!("http://127.0.0.1:{}/hermes/v1", config.listen_port);
            // Recheck after async proxy/config preparation; preserve all user
            // sections and commit the one file under the workspace ownership journal.
            verify_unchanged_snapshots(&snaps, "Hermes 配置已被其他程序修改")?;
            let bytes = crate::hermes_config::prepare_config(
                snaps[0].before.as_deref(),
                &base,
                &token,
                &s.model_id,
            )?;
            write_private(&paths[0], &bytes)?;
        } else if s.app_id == "claude-desktop" {
            crate::claude_desktop_config::apply_provider(db, &provider)?;
        } else if s.app_id == "claude" {
            let mut live = match read_optional(&paths[0])? {
                Some(b) => serde_json::from_slice::<Value>(&b)
                    .map_err(|_| AppError::Config("现有 Claude 配置损坏，未覆盖".into()))?,
                None => json!({}),
            };
            if !live.is_object() {
                return Err(AppError::Config("现有 Claude 配置不是对象".into()));
            }
            if live.get("env").is_none() {
                live["env"] = json!({});
            }
            let env = live["env"]
                .as_object_mut()
                .ok_or_else(|| AppError::Config("现有 env 配置损坏".into()))?;
            env.remove("ANTHROPIC_API_KEY");
            for (k, v) in provider.settings_config["env"].as_object().unwrap() {
                env.insert(k.clone(), v.clone());
            }
            write_private(&paths[0], &serde_json::to_vec_pretty(&live).unwrap())?;
        } else {
            // Native Responses: preserve unrelated TOML sections and auth fields.
            let config_path = &paths[0];
            let mut config: toml_edit::DocumentMut = match read_optional(config_path)? {
                Some(b) => String::from_utf8(b)
                    .map_err(|_| AppError::Config("现有 Codex 配置编码错误".into()))?
                    .parse()
                    .map_err(|_| AppError::Config("现有 Codex TOML 损坏，未覆盖".into()))?,
                None => toml_edit::DocumentMut::new(),
            };
            let incoming: toml_edit::DocumentMut = provider.settings_config["config"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap();
            config["model"] = incoming["model"].clone();
            config["model_provider"] = incoming["model_provider"].clone();
            if config.get("model_providers").is_none() {
                config["model_providers"] = toml_edit::Item::Table(toml_edit::Table::new());
            }
            config["model_providers"][crate::codex_config::CC_SWITCH_CODEX_MODEL_PROVIDER_ID] =
                incoming["model_providers"][crate::codex_config::CC_SWITCH_CODEX_MODEL_PROVIDER_ID]
                    .clone();
            config["model_provider"] =
                toml_edit::value(crate::codex_config::CC_SWITCH_CODEX_MODEL_PROVIDER_ID);
            write_private(config_path, config.to_string().as_bytes())?;
            let mut auth = match read_optional(&paths[1])? {
                Some(b) => serde_json::from_slice::<Value>(&b)
                    .map_err(|_| AppError::Config("现有 Codex 认证文件损坏".into()))?,
                None => json!({}),
            };
            if !auth.is_object() {
                return Err(AppError::Config("现有认证文件不是对象".into()));
            }
            auth["OPENAI_API_KEY"] = provider.settings_config["auth"]["OPENAI_API_KEY"].clone();
            write_private(&paths[1], &serde_json::to_vec_pretty(&auth).unwrap())?;
        }
        if reuse_takeover && s.app_id == "claude" {
            preserve_claude_migration_preferences(db, &snaps, needs_proxy).await?;
        }
        owned_after = snaps
            .iter()
            .map(|snap| {
                let mut v = snap.clone();
                v.after_fingerprint = read_optional(Path::new(&snap.path))?
                    .as_deref()
                    .map(fingerprint);
                Ok(v)
            })
            .collect::<Result<_, AppError>>()?;
        {
            let _guard = WORKSPACE_LOCK.lock()?;
            let mut doc = load(db)?;
            for snap in &owned_after {
                if let Some(x) = doc
                    .snapshots
                    .iter_mut()
                    .find(|x| x.operation_id == operation && x.path == snap.path)
                {
                    *x = snap.clone();
                }
            }
            save(db, &doc)?;
        }
        let checked = if needs_proxy {
            let config = db.get_proxy_config().await?;
            let url = format!("http://127.0.0.1:{}", config.listen_port);
            let token = if s.app_id == "hermes" {
                crate::hermes_config::gateway_token(db)?
            } else if s.app_id == "claude-desktop" {
                db.get_setting("claude_desktop_gateway_token")?
                    .unwrap_or_default()
            } else {
                "cc-switch-proxy".into()
            };
            probe_native(c, s, &url, &token).await
        } else {
            probe(c, &s.model_id, None).await
        };
        if !checked.0 {
            return Err(AppError::Message(format!("{}：{}", checked.1, checked.2)));
        }
        if s.app_id == "codex" {
            reasoning_message = Some(
                codex_effort::verify_and_publish(state, c, s, &projection, &mut owned_after)
                    .await?,
            );
        }
        if reuse_takeover && !needs_proxy {
            state
                .proxy_service
                .finish_takeover_release(false)
                .await
                .map_err(AppError::Message)?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = result {
        // During a normal synchronous write failure there is no await boundary
        // in file mutation. Capture its partial bundle before compensation.
        if owned_after.is_empty() {
            if snaps.iter().any(|snap| {
                read_optional(Path::new(&snap.path))
                    .ok()
                    .flatten()
                    .as_deref()
                    .map(fingerprint)
                    != snap.before_fingerprint
            }) {
                mark_recovery(db, operation, &s.app_id)?;
                return Err(AppError::Conflict(
                    "NEEDS_RECOVERY：部分写入无法确认所有权，未覆盖文件".into(),
                ));
            }
            owned_after = snaps.clone();
            for snap in &mut owned_after {
                snap.after_fingerprint = snap.before_fingerprint.clone();
            }
        }
        // First verify our written bytes, then compensate the CLI service, then
        // restore the exact snapshot bundle. Do not hide restore errors.
        for snap in &owned_after {
            if read_optional(Path::new(&snap.path))?
                .as_deref()
                .map(fingerprint)
                != snap.after_fingerprint
            {
                mark_recovery(db, operation, &s.app_id)?;
                return Err(AppError::Conflict(
                    "NEEDS_RECOVERY：验证期间配置被外部修改，停止补偿，需人工恢复".into(),
                ));
            }
        }
        if needs_proxy
            && !matches!(s.app_id.as_str(), "claude-desktop" | "hermes")
            && db.get_proxy_config_for_app(&s.app_id).await?.enabled
        {
            if was_running {
                state
                    .proxy_service
                    .release_takeover_for_migration(&s.app_id)
                    .await
            } else {
                state
                    .proxy_service
                    .set_takeover_for_app(&s.app_id, false)
                    .await
            }
            .map_err(AppError::Message)?;
        }
        for snap in &mut owned_after {
            snap.after_fingerprint = read_optional(Path::new(&snap.path))?
                .as_deref()
                .map(fingerprint);
        }
        restore_files(db, &owned_after)?;
        crate::settings::set_current_provider(&app, old_local.as_deref())?;
        if let Some(old) = old_db {
            db.set_current_provider(&s.app_id, &old)?;
        } else {
            db.delete_provider(&s.app_id, &provider_id)?;
        }
        if proxy_config.enabled {
            db.update_proxy_config_for_app(proxy_config.clone()).await?;
            if let Some(backup) = old_backup {
                db.save_live_backup(&s.app_id, &backup.original_config)
                    .await?;
            }
            if was_running {
                state
                    .proxy_service
                    .start()
                    .await
                    .map_err(AppError::Message)?;
            }
        }
        if !was_running
            && needs_proxy
            && !crate::claude_desktop_config::requires_local_gateway(db)?
            && !crate::hermes_config::requires_local_gateway(db)?
            && !db.is_live_takeover_active().await?
        {
            let _ = state.proxy_service.stop().await;
        }
        return Err(error);
    }
    let status = ClientStatus {
        app_id: s.app_id.clone(),
        installed: detected.installed,
        version: detected.version,
        state: if applied_client_needs_restart(&s.app_id) {
            "restart_required"
        } else {
            "configured"
        }
        .into(),
        model_id: Some(s.model_id.clone()),
        model_fallback_policy: s.model_fallback_policy.clone(),
        connection_id: Some(id.into()),
        applied_revision: Some(c.revision),
        restore_operation_id: Some(operation.into()),
        message: Some(
            reasoning_message.unwrap_or_else(|| "配置及文本验证通过；真实客户端任务待执行".into()),
        ),
        actions: vec!["open".into(), "restore".into()],
    };
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    set_doc_policy(&mut doc, &s.app_id, s.model_fallback_policy.clone());
    doc.clients.retain(|x| x.app_id != s.app_id);
    doc.clients.push(status);
    if let Some(backup) = doc
        .binding_backups
        .iter_mut()
        .find(|b| b.app_id == s.app_id && b.operation_id == operation)
    {
        backup.committed = true;
    }
    // Failed generations remain in run/journal audit history, but never become
    // the implicit restore target for a later request.
    doc.binding_backups
        .retain(|b| b.app_id != s.app_id || (b.committed && b.operation_id == operation));
    save(db, &doc)
}
async fn probe_native(
    c: &ConnectionRevision,
    s: &Selection,
    url: &str,
    key: &str,
) -> (bool, String, String) {
    let url = if s.app_id == "hermes" {
        format!("{url}/hermes/v1")
    } else if s.app_id == "claude-desktop" {
        format!("{url}/claude-desktop/v1")
    } else {
        url.to_owned()
    };
    let mut native = c.clone();
    native.base_url = url;
    native.api_key = key.into();
    native.protocol = if matches!(s.app_id.as_str(), "codex" | "hermes") {
        Protocol::Responses
    } else {
        Protocol::Messages
    };
    let model = if s.app_id == "claude-desktop" {
        "claude-sonnet-4-6"
    } else {
        &s.model_id
    };
    probe(&native, model, None).await
}
fn validate_snapshot_bundle(app: &str, snaps: &[Snapshot]) -> Result<(), AppError> {
    let expected = paths_for(app)?;
    let actual: std::collections::HashSet<PathBuf> =
        snaps.iter().map(|s| PathBuf::from(&s.path)).collect();
    if actual.len() != expected.len()
        || snaps.len() != expected.len()
        || expected.iter().any(|p| !actual.contains(p))
    {
        return Err(AppError::Config(
            "恢复快照不完整，拒绝修改文件或绑定".into(),
        ));
    }
    for s in snaps {
        if s.before.as_deref().map(fingerprint) != s.before_fingerprint {
            return Err(AppError::Config("恢复快照校验不一致".into()));
        }
    }
    Ok(())
}
fn begin_recovery_operation(db: &Database, app: &str, kind: &str) -> Result<String, AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    let id = format!("{kind}-{}", Uuid::new_v4());
    doc.journals.push(Journal {
        operation_id: id.clone(),
        payload_hash: fingerprint(app.as_bytes()),
        state: "running".into(),
        created_at: Utc::now().to_rfc3339(),
    });
    doc.runs.push(ActivationRun {
        operation_id: id.clone(),
        connection_id: kind.into(),
        revision: 0,
        state: "running".into(),
        items: vec![ActivationItem {
            app_id: app.into(),
            state: "running".into(),
            code: "RECOVERY_STARTED".into(),
            message: "恢复进行中".into(),
        }],
    });
    save(db, &doc)?;
    Ok(id)
}
fn finish_recovery_operation(db: &Database, id: &str, app: &str, ok: bool) -> Result<(), AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    let state = if ok { "completed" } else { "needs_recovery" };
    if let Some(j) = doc.journals.iter_mut().find(|j| j.operation_id == id) {
        j.state = state.into();
    }
    if let Some(r) = doc.runs.iter_mut().find(|r| r.operation_id == id) {
        r.state = state.into();
        for item in &mut r.items {
            item.state = if ok { "succeeded" } else { "failed" }.into();
            item.code = if ok {
                "RECOVERY_FINISHED"
            } else {
                "RECOVERY_INCOMPLETE"
            }
            .into();
            item.message = if ok {
                "恢复检查已完成"
            } else {
                "恢复未完成，保留文件级进度"
            }
            .into();
        }
    }
    if !ok {
        if let Some(c) = doc.clients.iter_mut().find(|c| c.app_id == app) {
            c.state = "needs_repair".into();
            c.message = Some("恢复未完成，文件级进度已保留；请处理冲突后重试".into());
        }
    }
    save(db, &doc)
}
fn restore_files(db: &Database, snaps: &[Snapshot]) -> Result<(), AppError> {
    for snap in snaps {
        let path = Path::new(&snap.path);
        let current = read_optional(path)?.as_deref().map(fingerprint);
        if current != snap.after_fingerprint && current != snap.before_fingerprint {
            return Err(AppError::Conflict("恢复前检测到外部修改，未覆盖".into()));
        }
    }
    for snap in snaps {
        let path = Path::new(&snap.path);
        let progress_id = format!("{}:{}:{}", snap.operation_id, snap.app_id, snap.path);
        // A durable intent precedes each write; completed hashes are stored
        // individually so interruption isn't misreported as whole-bundle success.
        db.set_setting(&format!("workspace_restore_progress_{}",fingerprint(progress_id.as_bytes())),&serde_json::to_string(&json!({"operationId":snap.operation_id,"appId":snap.app_id,"pathHash":fingerprint(snap.path.as_bytes()),"phase":"writing","expectedHash":snap.before_fingerprint})).unwrap())?;
        match &snap.before {
            Some(b) => write_private(path, b)?,
            None => {
                if path.exists() {
                    fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
                }
            }
        }
        db.set_setting(&format!("workspace_restore_progress_{}",fingerprint(progress_id.as_bytes())),&serde_json::to_string(&json!({"operationId":snap.operation_id,"appId":snap.app_id,"pathHash":fingerprint(snap.path.as_bytes()),"phase":"restored","expectedHash":snap.before_fingerprint})).unwrap())?;
    }
    Ok(())
}
pub fn get_run(db: &Database, operation_id: &str) -> Result<Option<ActivationRun>, AppError> {
    Ok(load(db)?
        .runs
        .into_iter()
        .find(|r| r.operation_id == operation_id))
}
pub fn cancel_run(db: &Database, operation_id: &str) -> Result<Option<ActivationRun>, AppError> {
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    if let Some(j) = doc
        .journals
        .iter_mut()
        .find(|j| j.operation_id == operation_id && j.state == "running")
    {
        j.state = "cancelled".into();
        save(db, &doc)?;
    }
    get_run(db, operation_id)
}
pub async fn restore_client(
    state: &crate::store::AppState,
    app: &str,
    expected: u64,
) -> Result<ClientStatus, AppError> {
    restore_client_target(state, app, expected, None).await
}

pub async fn restore_client_target(
    state: &crate::store::AppState,
    app: &str,
    expected: u64,
    expected_operation: Option<&str>,
) -> Result<ClientStatus, AppError> {
    let _activation = ACTIVATION_LOCK.lock().await;
    let _client_config = CLIENT_CONFIG_LOCK.lock().await;
    let operation = format!("restore-{}", Uuid::new_v4());
    {
        let _guard = WORKSPACE_LOCK.lock()?;
        let mut doc = load(&state.db)?;
        doc.journals.push(Journal {
            operation_id: operation.clone(),
            payload_hash: fingerprint(format!("{app}:{expected}").as_bytes()),
            state: "running".into(),
            created_at: Utc::now().to_rfc3339(),
        });
        doc.runs.push(ActivationRun {
            operation_id: operation.clone(),
            connection_id: "restore".into(),
            revision: expected,
            state: "running".into(),
            items: vec![],
        });
        save(&state.db, &doc)?;
    }
    let result = restore_client_inner(state, app, expected, expected_operation).await;
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(&state.db)?;
    let status = if result.is_ok() {
        "completed"
    } else {
        "needs_recovery"
    };
    if let Some(j) = doc
        .journals
        .iter_mut()
        .find(|j| j.operation_id == operation)
    {
        j.state = status.into();
    }
    if let Some(r) = doc.runs.iter_mut().find(|r| r.operation_id == operation) {
        r.state = status.into();
        r.items.push(ActivationItem {
            app_id: app.into(),
            state: if result.is_ok() {
                "succeeded"
            } else {
                "failed"
            }
            .into(),
            code: if result.is_ok() {
                "RESTORED"
            } else {
                "RESTORE_FAILED"
            }
            .into(),
            message: if result.is_ok() {
                "此前配置已恢复"
            } else {
                "恢复未完成，保留快照；请处理配置冲突后重试"
            }
            .into(),
        });
    }
    save(&state.db, &doc)?;
    result
}
async fn restore_client_inner(
    state: &crate::store::AppState,
    app: &str,
    expected: u64,
    expected_operation: Option<&str>,
) -> Result<ClientStatus, AppError> {
    let db = &state.db;
    let (backup, snaps) = {
        // Compare revision and operation target while operation/config and
        // document locks are held; release the document lock before any await.
        let _guard = WORKSPACE_LOCK.lock()?;
        let doc = load(db)?;
        let client = doc
            .clients
            .iter()
            .find(|c| c.app_id == app)
            .ok_or_else(|| AppError::InvalidInput("无可恢复绑定".into()))?;
        let pending = doc.binding_backups.iter().rev().find(|b| {
            b.app_id == app
                && !b.committed
                && doc
                    .runs
                    .iter()
                    .any(|r| r.operation_id == b.operation_id && r.state == "needs_recovery")
        });
        if client.applied_revision.unwrap_or(0) != expected {
            return Err(AppError::Conflict("生效版本已变化".into()));
        }
        let backup = pending
            .or_else(|| {
                doc.binding_backups
                    .iter()
                    .rev()
                    .find(|b| b.app_id == app && b.committed)
            })
            .ok_or_else(|| AppError::Config("恢复记录缺失或绑定未提交".into()))?
            .clone();
        if expected_operation.is_none()
            || expected_operation.is_some_and(|id| id != backup.operation_id)
        {
            return Err(AppError::Conflict("恢复目标已变化，请刷新状态".into()));
        }
        let snaps: Vec<_> = doc
            .snapshots
            .iter()
            .filter(|s| s.app_id == app && s.operation_id == backup.operation_id)
            .cloned()
            .collect();
        (backup, snaps)
    };
    validate_snapshot_bundle(app, &snaps)?;
    // Verify every fingerprint BEFORE touching takeover state.
    for snap in &snaps {
        let current = read_optional(Path::new(&snap.path))?
            .as_deref()
            .map(fingerprint);
        if current != snap.after_fingerprint && current != snap.before_fingerprint {
            return Err(AppError::Conflict("配置已被外部修改；恢复已停止".into()));
        }
    }
    if !matches!(app, "claude-desktop" | "hermes")
        && db.get_proxy_config_for_app(app).await?.enabled
    {
        state
            .proxy_service
            .set_takeover_for_app(app, false)
            .await
            .map_err(AppError::Message)?;
    }
    // takeover restore may change the owned bytes; only rewrite snapshots after
    // the precheck and serialized CLI restoration, no network await in between.
    let mut refreshed = snaps.clone();
    for snap in &mut refreshed {
        snap.after_fingerprint = read_optional(Path::new(&snap.path))?
            .as_deref()
            .map(fingerprint);
    }
    restore_files(db, &refreshed)?;
    let app_type = app_type(app)?;
    crate::settings::set_current_provider(&app_type, backup.previous_local.as_deref())?;
    if let Some(id) = backup.previous_db {
        db.set_current_provider(app, &id)?;
    } else {
        if let Some(id) = db.get_current_provider(app)? {
            db.delete_provider(app, &id)?;
        }
    }
    if backup.proxy_config.enabled {
        db.update_proxy_config_for_app(backup.proxy_config).await?;
        if let Some(original) = backup.live_backup {
            db.save_live_backup(app, &original).await?;
        }
        state
            .proxy_service
            .start()
            .await
            .map_err(AppError::Message)?;
    }
    let restored = backup
        .previous_client
        .unwrap_or_else(|| inspect_client(app));
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    set_doc_policy(&mut doc, app, backup.previous_model_fallback_policy);
    doc.clients.retain(|c| c.app_id != app);
    doc.clients.push(restored.clone());
    doc.binding_backups
        .retain(|b| !(b.app_id == app && b.operation_id == backup.operation_id));
    let remaining = doc
        .binding_backups
        .iter()
        .any(|b| b.operation_id == backup.operation_id && !b.committed);
    let operation_state = if remaining {
        "needs_recovery"
    } else {
        "completed"
    };
    for run in &mut doc.runs {
        if run.operation_id == backup.operation_id {
            run.state = operation_state.into();
            for item in &mut run.items {
                if item.app_id == app {
                    item.state = "succeeded".into();
                    item.code = "RESTORED".into();
                    item.message = "此前配置已恢复".into();
                }
            }
        }
    }
    for journal in &mut doc.journals {
        if journal.operation_id == backup.operation_id {
            journal.state = operation_state.into();
        }
    }
    save(db, &doc)?;
    Ok(restored)
}

pub async fn suspend_desktop_before_exit(state: &crate::store::AppState) -> Result<(), AppError> {
    let _activation = ACTIVATION_LOCK.lock().await;
    let _client_config = CLIENT_CONFIG_LOCK.lock().await;
    let operation =
        begin_recovery_operation(&state.db, "claude-desktop", "suspend_desktop_before_exit")?;
    let result = suspend_desktop_before_exit_inner(state).await;
    finish_recovery_operation(&state.db, &operation, "claude-desktop", result.is_ok())?;
    result
}
async fn suspend_desktop_before_exit_inner(state: &crate::store::AppState) -> Result<(), AppError> {
    let db = &state.db;
    if !state.proxy_service.is_running().await {
        return Ok(());
    }
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    let Some(backup) = doc
        .binding_backups
        .iter_mut()
        .rev()
        .find(|b| b.app_id == "claude-desktop" && b.committed)
    else {
        return Ok(());
    };
    let owned: Vec<Snapshot> = doc
        .snapshots
        .iter()
        .filter(|s| s.app_id == "claude-desktop" && s.operation_id == backup.operation_id)
        .cloned()
        .collect();
    if owned.is_empty() {
        return Err(AppError::Config(
            "Desktop workspace snapshot missing".into(),
        ));
    }
    validate_snapshot_bundle("claude-desktop", &owned)?;
    // Never overwrite a profile changed by the user while the app was running.
    for s in &owned {
        if read_optional(Path::new(&s.path))?
            .as_deref()
            .map(fingerprint)
            != s.after_fingerprint
        {
            return Err(AppError::Conflict(
                "Claude Desktop 配置已被外部修改，暂停已停止".into(),
            ));
        }
    }
    let suspended: Vec<Snapshot> = owned
        .iter()
        .map(|s| {
            let current = read_optional(Path::new(&s.path))?;
            Ok(Snapshot {
                operation_id: s.operation_id.clone(),
                app_id: s.app_id.clone(),
                path: s.path.clone(),
                before: current.clone(),
                before_fingerprint: current.as_deref().map(fingerprint),
                after_fingerprint: s.before_fingerprint.clone(),
            })
        })
        .collect::<Result<_, AppError>>()?;
    restore_files(db, &owned)?;
    backup.suspended = true;
    backup.suspended_files = suspended;
    if let Some(client) = doc
        .clients
        .iter_mut()
        .find(|c| c.app_id == "claude-desktop")
    {
        client.state = "needs_repair".into();
        client.message = Some("应用退出期间已暂存公司配置；下次启动将安全恢复".into());
    }
    save(db, &doc)
}

pub async fn resume_desktop_after_startup(state: &crate::store::AppState) -> Result<(), AppError> {
    let _activation = ACTIVATION_LOCK.lock().await;
    let _client_config = CLIENT_CONFIG_LOCK.lock().await;
    let operation =
        begin_recovery_operation(&state.db, "claude-desktop", "resume_desktop_after_startup")?;
    let result = resume_desktop_after_startup_inner(state).await;
    finish_recovery_operation(&state.db, &operation, "claude-desktop", result.is_ok())?;
    result
}
async fn resume_desktop_after_startup_inner(
    state: &crate::store::AppState,
) -> Result<(), AppError> {
    let db = &state.db;
    if !state.proxy_service.is_running().await {
        return Ok(());
    }
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    let Some(backup) = doc
        .binding_backups
        .iter_mut()
        .rev()
        .find(|b| b.app_id == "claude-desktop" && b.committed && b.suspended)
    else {
        return Ok(());
    };
    validate_snapshot_bundle("claude-desktop", &backup.suspended_files)?;
    for s in &backup.suspended_files {
        if read_optional(Path::new(&s.path))?
            .as_deref()
            .map(fingerprint)
            != s.after_fingerprint
        {
            return Err(AppError::Conflict(
                "Claude Desktop 启动前配置已被外部修改，未覆盖".into(),
            ));
        }
    }
    let current_id = crate::settings::get_effective_current_provider(
        db,
        &crate::app_config::AppType::ClaudeDesktop,
    )?;
    let Some(id) = current_id else {
        return Err(AppError::Conflict(
            "Desktop 当前供应商已变化，未恢复公司配置".into(),
        ));
    };
    let Some(provider) = db.get_provider_by_id(&id, "claude-desktop")? else {
        return Err(AppError::Conflict(
            "Desktop 当前供应商缺失，未恢复公司配置".into(),
        ));
    };
    if !is_workspace_provider(&provider) {
        return Err(AppError::Conflict(
            "Desktop 当前供应商不是该工作区绑定".into(),
        ));
    }
    let resolved = resolve_provider(db, "claude-desktop", provider)?;
    crate::claude_desktop_config::apply_provider(db, &resolved)?;
    for s in doc
        .snapshots
        .iter_mut()
        .filter(|s| s.app_id == "claude-desktop" && s.operation_id == backup.operation_id)
    {
        s.after_fingerprint = read_optional(Path::new(&s.path))?
            .as_deref()
            .map(fingerprint);
    }
    backup.suspended = false;
    backup.suspended_files.clear();
    if let Some(client) = doc
        .clients
        .iter_mut()
        .find(|c| c.app_id == "claude-desktop")
    {
        client.state = if client_running("claude-desktop") {
            "restart_required"
        } else {
            "configured"
        }
        .into();
        client.message = Some("公司配置已在启动后恢复；请重启 Claude Desktop 使其生效".into());
    }
    save(db, &doc)
}

pub async fn reconcile_after_startup(state: &crate::store::AppState) -> Result<(), AppError> {
    let _activation = ACTIVATION_LOCK.lock().await;
    let _client_config = CLIENT_CONFIG_LOCK.lock().await;
    let _guard = WORKSPACE_LOCK.lock()?;
    let db = &state.db;
    let mut doc = load(db)?;
    for app in ["claude", "codex", "claude-desktop", "hermes"] {
        let Some(backup) = doc
            .binding_backups
            .iter()
            .rev()
            .find(|b| b.app_id == app && b.committed)
        else {
            continue;
        };
        let mismatch = doc
            .snapshots
            .iter()
            .filter(|s| s.app_id == app && s.operation_id == backup.operation_id)
            .any(|s| {
                read_optional(Path::new(&s.path))
                    .ok()
                    .flatten()
                    .as_deref()
                    .map(fingerprint)
                    != s.after_fingerprint
            });
        if mismatch {
            if let Some(client) = doc.clients.iter_mut().find(|c| c.app_id == app) {
                client.state = "needs_repair".into();
                client.message =
                    Some("配置与已应用版本不一致；未自动接纳外部文件，请恢复或重新验证配置".into());
            }
        }
    }
    save(db, &doc)
}

#[cfg(not(windows))]
fn executable_candidates() -> Vec<PathBuf> {
    let mut paths = vec![
        get_home_dir().join(".local/bin/claude"),
        get_home_dir().join(".npm-global/bin/claude"),
        PathBuf::from("/opt/homebrew/bin/claude"),
        PathBuf::from("/usr/local/bin/claude"),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&path).map(|p| p.join("claude")));
    }
    paths
}
#[cfg(windows)]
fn executable_candidates() -> Vec<PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let path_dirs = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    platform::windows_cli_candidates(&get_home_dir(), appdata.as_deref(), &path_dirs)
}
fn hermes_executable() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["hermes.exe", "hermes.cmd", "hermes.bat"]
    } else {
        &["hermes"]
    };
    let mut dirs = vec![
        get_home_dir().join(".local/bin"),
        crate::hermes_config::get_hermes_dir().join("hermes-agent/.venv/bin"),
        get_home_dir().join("hermes-agent/.venv/bin"),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.iter()
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file())
}
fn cli_executable() -> Option<PathBuf> {
    executable_candidates().into_iter().find(|p| p.is_file())
}
#[cfg(not(windows))]
fn app_bundle_candidates(app: &str) -> Vec<PathBuf> {
    let names: &[&str] = match app {
        // New Codex desktop releases are distributed inside ChatGPT.app;
        // older standalone releases used Codex.app.
        "codex" => &["Codex.app", "ChatGPT.app"],
        "claude-desktop" => &["Claude.app"],
        _ => &[],
    };
    names
        .iter()
        .flat_map(|name| {
            [
                PathBuf::from("/Applications").join(name),
                get_home_dir().join("Applications").join(name),
            ]
        })
        .collect()
}
#[cfg(not(windows))]
fn app_bundle(app: &str) -> Option<PathBuf> {
    app_bundle_candidates(app).into_iter().find(|p| p.is_dir())
}
#[cfg(windows)]
fn app_bundle(app: &str) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| get_home_dir().join("AppData/Local"));
    platform::windows_desktop_executable(app, &local)
}
#[cfg(windows)]
fn windows_store_app_id(app: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    // No verified Store identity is available for the other clients yet.
    if app != "codex" {
        return None;
    }
    let mut query = Command::new("powershell.exe");
    query.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-StartApps -ErrorAction Stop | Where-Object { $_.AppID -eq 'OpenAI.Codex_2p2nqsd0c76g0!App' } | ForEach-Object { $_.Name + [char]9 + $_.AppID }",
        ])
        .creation_flags(0x08000000);
    let output = client_launch::run_bounded(&mut query, Duration::from_secs(5)).ok()?;
    if !output.status.success() {
        return None;
    }
    platform::find_windows_store_app_id(app, &String::from_utf8_lossy(&output.stdout))
}
#[cfg(windows)]
fn windows_client_available(app: &str) -> bool {
    app_bundle(app).is_some() || windows_store_app_id(app).is_some()
}
fn applied_client_needs_restart(app: &str) -> bool {
    if app == "codex" {
        return client_launch::restart_pending(&mut client_launch::DesktopControl {
            app: app.into(),
            target: app_bundle(app),
        });
    }
    client_running(app)
}

#[cfg(not(windows))]
fn client_running(app: &str) -> bool {
    let names: &[&str] = match app {
        "claude" => &["claude", "Claude Code"],
        "hermes" => &["hermes"],
        "claude-desktop" => &["Claude"],
        _ => return false,
    };
    names.iter().any(|name| {
        Command::new("/usr/bin/pgrep")
            .args(["-x", name])
            .output()
            .is_ok_and(|o| o.status.success())
    })
}
#[cfg(windows)]
fn client_running(app: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let images: &[&str] = match app {
        "claude-desktop" => &["Claude.exe"],
        _ => return false,
    };
    images.iter().any(|image| {
        let mut query = Command::new("tasklist.exe");
        query
            .args(["/FI", &format!("IMAGENAME eq {image}"), "/FO", "CSV", "/NH"])
            .creation_flags(0x08000000); // CREATE_NO_WINDOW
        client_launch::run_bounded(&mut query, Duration::from_secs(3)).is_ok_and(|output| {
            output.status.success()
                && platform::tasklist_contains(&String::from_utf8_lossy(&output.stdout), image)
        })
    })
}
#[cfg(test)]
fn policy_for_app(
    db: &Database,
    app: &str,
) -> Result<Option<crate::provider::ModelFallbackPolicy>, AppError> {
    Ok(load(db)?.model_fallback_policies.get(app).cloned())
}

/// A new projection pins the policy to that binding generation. The explicit
/// null is meaningful: it disables fallback instead of inheriting an app policy.
/// Old projections without this field retain the legacy app-level behavior.
pub(crate) fn policy_for_provider(
    db: &Database,
    app: &str,
    provider: &Provider,
) -> Result<Option<crate::provider::ModelFallbackPolicy>, AppError> {
    let doc = load(db)?;
    let reference = provider
        .settings_config
        .get("ccSwitchWorkspace")
        .and_then(Value::as_object);
    match reference {
        Some(reference) => reference_policy(&doc, app, reference),
        None => Ok(None),
    }
}

fn reference_policy(
    doc: &WorkspaceDoc,
    app: &str,
    reference: &serde_json::Map<String, Value>,
) -> Result<Option<crate::provider::ModelFallbackPolicy>, AppError> {
    if let Some(value) = reference.get("modelFallbackPolicy") {
        serde_json::from_value(value.clone())
            .map_err(|_| AppError::Config("工作区模型降级策略损坏".into()))
    } else {
        Ok(doc.model_fallback_policies.get(app).cloned())
    }
}

fn set_doc_policy(
    doc: &mut WorkspaceDoc,
    app: &str,
    policy: Option<crate::provider::ModelFallbackPolicy>,
) {
    match policy {
        Some(policy) => {
            doc.model_fallback_policies.insert(app.into(), policy);
        }
        None => {
            doc.model_fallback_policies.remove(app);
        }
    }
}

fn inspect_client(app: &str) -> ClientStatus {
    #[cfg(not(windows))]
    let bundle = app_bundle(app);
    let installed = if app == "hermes" {
        hermes_executable().is_some()
    } else if app == "claude" {
        cli_executable().is_some()
    } else {
        #[cfg(windows)]
        {
            windows_client_available(app)
        }
        #[cfg(not(windows))]
        {
            bundle.is_some()
        }
    };
    #[cfg(not(windows))]
    let version = bundle
        .as_ref()
        .and_then(|p| {
            Command::new("/usr/libexec/PlistBuddy")
                .args(["-c", "Print :CFBundleShortVersionString"])
                .arg(p.join("Contents/Info.plist"))
                .output()
                .ok()
        })
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    #[cfg(windows)]
    let version = None;
    ClientStatus {
        app_id: app.into(),
        installed,
        version,
        state: if installed {
            "not_configured"
        } else {
            "not_installed"
        }
        .into(),
        model_id: None,
        model_fallback_policy: None,
        connection_id: None,
        applied_revision: None,
        restore_operation_id: None,
        message: if installed {
            None
        } else {
            Some(
                if cfg!(windows) && app == "codex" {
                    "未检测到 Codex/ChatGPT 桌面安装；请确认已安装桌面版或 Microsoft Store 版"
                } else {
                    "未检测到安装；请按公司指引安装此客户端，不影响其他客户端"
                }
                .into(),
            )
        },
        actions: vec![if installed { "configure" } else { "install" }.into()],
    }
}
#[cfg(any(not(windows), test))]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}
#[cfg(any(not(windows), test))]
fn cli_launch_script(app: &str, target: &Path, directory: &Path) -> Result<String, String> {
    let executable = if app == "hermes" {
        format!(
            "env HERMES_HOME={} {}",
            shell_quote(
                &crate::hermes_config::get_absolute_hermes_dir()
                    .map_err(String::from)?
                    .to_string_lossy()
            ),
            shell_quote(&target.to_string_lossy())
        )
    } else {
        shell_quote(&target.to_string_lossy())
    };
    Ok(format!(
        "cd -- {} && {}",
        shell_quote(&directory.to_string_lossy()),
        executable
    ))
}

pub fn launch_client(
    app: &str,
    workspace: Option<&str>,
    restart: bool,
) -> Result<LaunchResult, AppError> {
    app_type(app)?;
    if app == "hermes" {
        crate::hermes_config::get_absolute_hermes_dir()?;
    }
    let target = if app == "hermes" {
        hermes_executable()
    } else if app == "claude" {
        cli_executable()
    } else {
        app_bundle(app)
    };
    #[cfg(windows)]
    let store_id = if app == "codex" && target.is_none() {
        use std::os::windows::process::CommandExt;
        let mut query = Command::new("powershell.exe");
        query
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-StartApps -ErrorAction Stop | Where-Object { $_.AppID -eq 'OpenAI.Codex_2p2nqsd0c76g0!App' } | ForEach-Object { $_.Name + [char]9 + $_.AppID }",
            ])
            .creation_flags(0x08000000);
        let output = client_launch::run_bounded(&mut query, Duration::from_secs(5))
            .map_err(AppError::Message)?;
        platform::find_windows_store_app_id(app, &String::from_utf8_lossy(&output.stdout))
    } else {
        None
    };
    #[cfg(not(windows))]
    let store_id: Option<String> = None;
    if target.is_none() && store_id.is_none() {
        return Ok(LaunchResult {
            app_id: app.into(),
            launched: false,
            message: "未检测到客户端安装，请先安装".into(),
        });
    }
    #[cfg(windows)]
    if app == "codex"
        && store_id.is_some()
        && !platform::codex_store_home_supported(
            &crate::codex_config::get_codex_config_dir(),
            &get_home_dir().join(".codex"),
            std::env::var_os("CODEX_HOME").as_deref(),
        )
    {
        return Ok(LaunchResult {
            app_id: app.into(), launched: false,
            message: "Microsoft Store 启动入口无法确认自定义配置目录。请将工具的 Codex 配置目录与客户端默认的用户目录 .codex 对齐，并检查 CODEX_HOME 后重试；尚未确认模型配置加载".into(),
        });
    }
    let directory = if matches!(app, "claude" | "hermes") {
        let dir = workspace.map(PathBuf::from).unwrap_or_else(get_home_dir);
        if !dir.is_dir() {
            return Err(AppError::InvalidInput("请选择存在的项目目录".into()));
        }
        Some(dir)
    } else {
        None
    };
    let mut control = client_launch::DesktopControl {
        app: app.into(),
        target: target.clone(),
    };
    let verified = control.verified_identity();
    let result = client_launch::execute_launch(
        &mut control,
        matches!(app, "claude" | "hermes"),
        restart,
        verified,
        || {
            open_client_target(
                app,
                target.as_deref(),
                store_id.as_deref(),
                directory.as_deref(),
            )
        },
    )
    .map_err(AppError::Message)?;
    Ok(LaunchResult {
        app_id: app.into(),
        launched: result.launched,
        message: result.message,
    })
}

fn open_client_target(
    app: &str,
    target: Option<&Path>,
    store_id: Option<&str>,
    directory: Option<&Path>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        if let Some(target) = target {
            let mut command = if app == "codex" {
                platform::windows_codex_launch_command(
                    target,
                    &crate::codex_config::get_codex_config_dir(),
                )
            } else {
                platform::windows_launch_command(target, directory)
            };
            if app == "hermes" {
                command.env(
                    "HERMES_HOME",
                    crate::hermes_config::get_absolute_hermes_dir().map_err(String::from)?,
                );
            }
            command
                .spawn()
                .map_err(|_| "无法打开客户端，请检查安装或权限".to_string())?;
        } else {
            let id = store_id.ok_or_else(|| "无法定位 Microsoft Store 客户端入口".to_string())?;
            Command::new("explorer.exe")
                .arg(format!("shell:AppsFolder\\{id}"))
                .spawn()
                .map_err(|_| "无法打开 Microsoft Store 客户端".to_string())?;
        }
        let _ = app;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = store_id;
        let target = target.ok_or_else(|| "无法定位客户端入口".to_string())?;
        let mut command = if matches!(app, "claude" | "hermes") {
            let directory = directory.ok_or_else(|| "请选择项目目录".to_string())?;
            let script = cli_launch_script(app, target, directory)?;
            let mut command = Command::new("/usr/bin/osascript");
            command.args(["-e", "on run argv\n tell application \"Terminal\"\n do script (item 1 of argv)\n end tell\nend run"]).arg(script);
            command
        } else if app == "codex" {
            platform::macos_codex_launch_command(
                target,
                &crate::codex_config::get_codex_config_dir(),
            )
        } else {
            let mut command = Command::new("/usr/bin/open");
            command.arg(target);
            command
        };
        client_launch::run_bounded(&mut command, Duration::from_secs(5)).map(|_| ())
    }
}

pub fn launch_client_and_record(
    db: &Database,
    app: &str,
    workspace: Option<&str>,
    restart: bool,
) -> Result<LaunchResult, AppError> {
    let _config = ordinary_config_guard()?;
    let before = load(db)?
        .clients
        .into_iter()
        .find(|client| client.app_id == app);
    let result = launch_client(app, workspace, restart)?;
    record_client_launch(db, app, before.as_ref(), &result)?;
    Ok(result)
}

fn record_client_launch(
    db: &Database,
    app: &str,
    before: Option<&ClientStatus>,
    result: &LaunchResult,
) -> Result<(), AppError> {
    if !result.launched {
        return Ok(());
    }
    let Some(before) = before else {
        return Ok(());
    };
    let _guard = WORKSPACE_LOCK.lock()?;
    let mut doc = load(db)?;
    if let Some(client) = doc.clients.iter_mut().find(|client| {
        client.app_id == app
            && client.connection_id == before.connection_id
            && client.applied_revision == before.applied_revision
            && client.restore_operation_id == before.restore_operation_id
            && client.model_id == before.model_id
    }) {
        if client.state == "restart_required" {
            client.state = "configured".into();
        }
        if matches!(client.state.as_str(), "configured" | "restart_required") {
            client.message = Some(result.message.clone());
        }
    }
    save(db, &doc)
}

pub fn diagnostics(db: &Database) -> Result<String, AppError> {
    let doc = load(db)?;
    serde_json::to_string(&json!({"connectionCount":doc.connections.len(),"clients":doc.clients.iter().map(|c|json!({"appId":c.app_id,"state":c.state,"appliedRevision":c.applied_revision})).collect::<Vec<_>>(),"runs":doc.runs.iter().map(|r|json!({"operationId":r.operation_id,"state":r.state,"items":r.items.iter().map(|i|json!({"appId":i.app_id,"state":i.state,"code":i.code})).collect::<Vec<_>>()})).collect::<Vec<_>>(),"schema":"business_workspace_v1","credentialsAtRest":"plain SQLite; not Keychain/encrypted","realClientAcceptance":"pending"})).map_err(|e|AppError::Config(e.to_string()))
}

/// Whether this provider is a workspace-owned compatibility projection.
pub fn is_workspace_provider(provider: &Provider) -> bool {
    provider
        .settings_config
        .get("ccSwitchWorkspace")
        .and_then(Value::as_object)
        .and_then(|o| o.get("connectionId"))
        .and_then(Value::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false)
}

/// Remove resolved credentials before returning an owned provider to callers.
pub fn redact_provider(provider: &mut Provider) {
    if is_workspace_provider(provider) {
        let reference = provider.settings_config.get("ccSwitchWorkspace").cloned();
        provider.settings_config = json!({"ccSwitchWorkspace": reference});
    }
}

/// Normalize an owned projection before database persistence.
pub fn projection_for_storage(provider: &Provider) -> Provider {
    let mut projection = provider.clone();
    redact_provider(&mut projection);
    projection
}

/// Resolve an owned keyless provider projection against its immutable revision.
pub fn resolve_provider(
    db: &Database,
    app_type: &str,
    provider: Provider,
) -> Result<Provider, AppError> {
    let reference = provider
        .settings_config
        .get("ccSwitchWorkspace")
        .and_then(|v| v.as_object())
        .cloned();
    let Some(reference) = reference else {
        return Ok(provider);
    };
    let id = reference
        .get("connectionId")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Config("owned provider missing connectionId".into()))?;
    let rev = reference
        .get("revision")
        .and_then(Value::as_u64)
        .ok_or_else(|| AppError::Config("owned provider missing revision".into()))?;
    let doc = load(db)?;
    let c = find_connection(&doc, id, rev)?;
    let mut resolved = provider;
    let model = reference
        .get("modelId")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut base = validate_base_url(&c.base_url)?;
    if base.path().trim_end_matches('/').is_empty() {
        base.set_path("/v1");
    }
    let base = base.to_string().trim_end_matches('/').to_owned();
    let api_format = match c.protocol {
        Protocol::Messages => "anthropic",
        Protocol::Chat => "openai_chat",
        Protocol::Responses => "openai_responses",
    };
    let settings = match app_type {
        "claude" | "claude-desktop" => json!({"env":{
            "ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":c.api_key,"ANTHROPIC_MODEL":model,
            "ANTHROPIC_DEFAULT_OPUS_MODEL":model,"ANTHROPIC_DEFAULT_SONNET_MODEL":model,"ANTHROPIC_DEFAULT_HAIKU_MODEL":model
        }}),
        "hermes" => {
            let config = format!(
                "model_provider = \"hermes_workspace\"\nmodel = {}\n[model_providers.hermes_workspace]\nname = \"Hermes Workspace\"\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
                serde_json::to_string(model).unwrap(), serde_json::to_string(&base).unwrap(),
            );
            json!({"auth":{"OPENAI_API_KEY":c.api_key},"config":config})
        }
        "codex" => {
            let provider_id = match reference.get("codexProviderId") {
                None => LEGACY_CODEX_PROVIDER_ID,
                Some(Value::String(id))
                    if id == LEGACY_CODEX_PROVIDER_ID
                        || id == crate::codex_config::CC_SWITCH_CODEX_MODEL_PROVIDER_ID =>
                {
                    id
                }
                _ => return Err(AppError::Config("工作区 Codex provider ID 无效".into())),
            };
            let label = if provider_id == LEGACY_CODEX_PROVIDER_ID {
                "Company Workspace"
            } else {
                "CC Switch Custom"
            };
            let config = format!("model_provider = {}\nmodel = {}\nmodel_reasoning_effort = \"none\"\n[model_providers.{provider_id}]\nname = {}\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = true\n", serde_json::to_string(provider_id).unwrap(), serde_json::to_string(model).unwrap(), serde_json::to_string(label).unwrap(), serde_json::to_string(&base).unwrap());
            // The desktop picker reads the external catalog independently of
            // config.model. Publish this binding's model on every resolution,
            // including startup reprojection and legacy keyless projections.
            // Fallbacks stay internal to the router, not selectable client models.
            let levels = codex_effort::catalog_levels(&reference);
            json!({"auth":{"OPENAI_API_KEY":c.api_key},"config":config,
                "modelCatalog":{"models":[{"model":model,"displayName":model,
                    "reasoningLevels":levels,"defaultReasoningLevel":"none"}]}})
        }
        _ => return Ok(resolved),
    };
    let mut meta = resolved.meta.clone().unwrap_or_default();
    meta.api_format = Some(api_format.into());
    meta.common_config_enabled = Some(false);
    meta.model_fallback_enabled = Some(
        reference_policy(&doc, app_type, &reference)?.is_some_and(|policy| policy.is_effective()),
    );
    if app_type == "claude-desktop" {
        meta.claude_desktop_mode = Some(crate::provider::ClaudeDesktopMode::Proxy);
        meta.claude_desktop_model_routes =
            ["claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5"]
                .into_iter()
                .map(|id| {
                    (
                        id.into(),
                        crate::provider::ClaudeDesktopModelRoute {
                            model: model.into(),
                            label_override: Some(model.into()),
                            supports_1m: Some(false),
                        },
                    )
                })
                .collect();
    }
    resolved.meta = Some(meta);
    resolved.settings_config = settings;
    resolved.settings_config["ccSwitchWorkspace"] = Value::Object(reference);
    Ok(resolved)
}

#[cfg(test)]
#[path = "workspace_hermes_tests.rs"]
mod hermes_tests;

#[cfg(test)]
#[path = "workspace_activation_tests.rs"]
mod activation_tests;

#[cfg(test)]
#[path = "workspace_codex_binding_tests.rs"]
mod codex_binding_tests;

#[cfg(test)]
#[path = "workspace_receipt_tests.rs"]
mod receipt_tests;

#[cfg(test)]
#[path = "workspace_discovery_tests.rs"]
mod discovery_tests;

#[cfg(test)]
#[path = "workspace_full_journey_tests.rs"]
mod full_journey_tests;

#[cfg(test)]
#[path = "workspace_launch_tests.rs"]
mod launch_tests;

#[cfg(test)]
#[path = "workspace_migration_tests.rs"]
mod migration_tests;

#[cfg(test)]
#[path = "workspace_fallback_tests.rs"]
mod fallback_tests;

#[cfg(test)]
#[path = "workspace_validation_tests.rs"]
mod validation_tests;

#[cfg(test)]
#[path = "workspace_regression.rs"]
mod regression;

#[cfg(test)]
#[path = "workspace_review_tests.rs"]
mod review_tests;

#[cfg(test)]
#[path = "workspace_live_probe_tests.rs"]
mod live_probe_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(windows))]
    fn codex_detection_includes_chatgpt_bundle_alias() {
        let candidates = app_bundle_candidates("codex");
        assert!(candidates
            .iter()
            .any(|p| p.ends_with("/Applications/Codex.app")));
        assert!(candidates
            .iter()
            .any(|p| p.ends_with("/Applications/ChatGPT.app")));
    }

    #[test]
    #[cfg(not(windows))]
    fn claude_desktop_detection_does_not_include_codex_alias() {
        let candidates = app_bundle_candidates("claude-desktop");
        assert!(candidates.iter().all(|p| !p.ends_with("ChatGPT.app")));
    }

    #[test]
    fn workspace_projection_is_identified_for_routing_precedence() {
        let provider = Provider::with_id(
            "workspace-binding".into(),
            "Workspace".into(),
            json!({"ccSwitchWorkspace":{"connectionId":"company","revision":1,"modelId":"model"}}),
            None,
        );
        assert!(is_workspace_provider(&provider));
    }

    #[test]
    fn ordinary_provider_is_not_identified_as_workspace_binding() {
        let provider = Provider::with_id(
            "legacy-provider".into(),
            "Legacy".into(),
            json!({"env":{"OPENAI_API_KEY":"redacted-test-value"}}),
            None,
        );
        assert!(!is_workspace_provider(&provider));
    }

    #[test]
    fn rejects_urls_with_credentials_redirect_targets_or_fragments() {
        assert!(validate_base_url("https://gateway.example/v1").is_ok());
        for v in [
            "ftp://gateway.example",
            "https://user:pass@gateway.example",
            "https://gateway.example/api?key=secret",
            "https://gateway.example/api#fragment",
        ] {
            assert!(validate_base_url(v).is_err(), "{v}");
        }
    }
    #[test]
    fn owned_projection_redaction_preserves_only_reference() {
        let mut provider = Provider::with_id(
            "owned".into(),
            "Owned".into(),
            json!({"ccSwitchWorkspace":{"connectionId":"c1","revision":2,"modelId":"m"},"env":{"TOKEN":"secret"}}),
            None,
        );
        assert!(is_workspace_provider(&provider));
        redact_provider(&mut provider);
        assert_eq!(
            provider.settings_config,
            json!({"ccSwitchWorkspace":{"connectionId":"c1","revision":2,"modelId":"m"}})
        );
        assert_eq!(
            projection_for_storage(&provider).settings_config,
            provider.settings_config
        );
    }

    #[test]
    #[serial_test::serial]
    fn saves_connection_keeps_old_revision_and_resolves_it() {
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let db = crate::database::Database::init().unwrap();
        let first = save_connection(
            &db,
            ConnectionDraft {
                id: None,
                name: "Company".into(),
                base_url: "https://gateway.example/v1".into(),
                api_key: Some("old-key".into()),
                protocol: Protocol::Messages,
            },
            None,
        )
        .unwrap();
        let updated = save_connection(
            &db,
            ConnectionDraft {
                id: Some(first.id.clone()),
                name: "Company 2".into(),
                base_url: "https://gateway.example/v2".into(),
                api_key: Some("new-key".into()),
                protocol: Protocol::Chat,
            },
            Some(first.revision),
        )
        .unwrap();
        assert_eq!(updated.revision, 2);
        let projection = Provider::with_id(
            "owned".into(),
            "Owned".into(),
            json!({"ccSwitchWorkspace":{"connectionId":first.id,"revision":1,"modelId":"model"}}),
            None,
        );
        let resolved = resolve_provider(&db, "claude", projection).unwrap();
        assert_eq!(
            resolved.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "old-key"
        );
        assert_eq!(
            resolved.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://gateway.example/v1"
        );
        match previous {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn activation_writes_fixture_and_restore_detects_external_edit() {
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        crate::settings::reload_settings().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                axum::Router::new().route(
                    "/v1/messages",
                    axum::routing::post(|| async {
                        axum::Json(json!({"content":[{"type":"text","text":"OK"}]}))
                    }),
                ),
            )
            .await
            .unwrap();
        });
        let db = std::sync::Arc::new(crate::database::Database::init().unwrap());
        let state = crate::store::AppState::new(db.clone());
        let connection = save_connection(
            &db,
            ConnectionDraft {
                id: None,
                name: "Company".into(),
                base_url: format!("http://{address}/v1"),
                api_key: Some("fake-key".into()),
                protocol: Protocol::Messages,
            },
            None,
        )
        .unwrap();
        let run = activate(
            &state,
            "workspace-0-op-fixture".into(),
            connection.id.clone(),
            connection.revision,
            vec![Selection {
                app_id: "claude".into(),
                model_id: "company-model".into(),
                model_fallback_policy: None,
            }],
        )
        .await
        .unwrap();
        assert_eq!(run.state, "completed");
        assert_eq!(run.items[0].state, "succeeded");
        let path = crate::config::get_claude_settings_path();
        assert!(path.exists());
        std::fs::write(&path, b"external edit").unwrap();
        let error = restore_client_target(
            &state,
            "claude",
            connection.revision,
            Some("workspace-0-op-fixture"),
        )
        .await
        .unwrap_err();
        server.abort();
        assert!(matches!(error, AppError::Conflict(_)));
        match previous {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}
