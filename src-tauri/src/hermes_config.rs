//! Workspace-owned Hermes provider. Upstream credentials stay in CC Switch.
use crate::{database::Database, error::AppError};
use serde_yaml::{Mapping, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PROVIDER: &str = "cc-switch";
const TOKEN_KEY: &str = "hermes_gateway_token";
static TOKEN_LOCK: Mutex<()> = Mutex::new(());

pub fn get_hermes_dir() -> PathBuf {
    let settings = crate::settings::get_settings();
    let directory = settings
        .hermes_config_dir
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("HERMES_HOME")
                .ok()
                .filter(|value| !value.trim().is_empty())
        });
    resolve_directory(
        directory.as_deref(),
        &crate::config::get_home_dir(),
        std::env::current_dir().ok().as_deref(),
    )
}

fn resolve_directory(directory: Option<&str>, home: &Path, cwd: Option<&Path>) -> PathBuf {
    let path = match directory.map(str::trim) {
        Some("~") => home.to_path_buf(),
        Some(value) if value.starts_with("~/") => home.join(&value[2..]),
        Some(value) => PathBuf::from(value),
        None => home.join(".hermes"),
    };
    if path.is_absolute() {
        path
    } else {
        // Pin relative configuration to the tool's cwd before a launcher cd's
        // into the project. If cwd is unavailable, effect boundaries fail closed.
        cwd.map(|cwd| cwd.join(&path)).unwrap_or(path)
    }
}

fn require_absolute(path: PathBuf) -> Result<PathBuf, AppError> {
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(AppError::Config(
            "无法确定 Hermes 配置的绝对目录；请设置绝对路径后重试".into(),
        ))
    }
}

pub fn get_absolute_hermes_dir() -> Result<PathBuf, AppError> {
    require_absolute(get_hermes_dir())
}

pub fn get_hermes_config_path() -> Result<PathBuf, AppError> {
    Ok(get_absolute_hermes_dir()?.join("config.yaml"))
}

fn invalid_config() -> AppError {
    AppError::Config("现有 Hermes YAML 配置损坏或结构无效，未覆盖".into())
}

fn key(value: &str) -> Value {
    Value::String(value.into())
}

fn mapping(config: &Value, field: &str) -> Result<Mapping, AppError> {
    match config.get(field) {
        None | Some(Value::Null) => Ok(Mapping::new()),
        Some(Value::Mapping(value)) => Ok(value.clone()),
        _ => Err(invalid_config()),
    }
}

/// Prepare a complete replacement before touching disk; workspace snapshots own rollback.
/// Both provider representations intentionally agree so older Hermes versions can still
/// resolve this named endpoint. New versions deduplicate the matching name/URL/model.
pub fn prepare_config(
    existing: Option<&[u8]>,
    base_url: &str,
    token: &str,
    model: &str,
) -> Result<Vec<u8>, AppError> {
    let url = url::Url::parse(base_url)
        .map_err(|_| AppError::InvalidInput("Hermes 本地网关地址无效".into()))?;
    if url.scheme() != "http"
        || url.host_str() != Some("127.0.0.1")
        || url.path().trim_end_matches('/') != "/hermes/v1"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || token.trim().is_empty()
        || token.chars().any(char::is_control)
        || model.trim().is_empty()
        || model.chars().any(char::is_control)
    {
        return Err(AppError::InvalidInput("Hermes 网关或模型参数无效".into()));
    }
    let config: Value = match existing {
        Some(bytes) if bytes.len() > 2 * 1024 * 1024 => return Err(invalid_config()),
        Some(bytes) => serde_yaml::from_slice(bytes).map_err(|_| invalid_config())?,
        None => Value::Mapping(Mapping::new()),
    };
    let mut root = match &config {
        Value::Mapping(value) => value.clone(),
        Value::Null => Mapping::new(),
        _ => return Err(invalid_config()),
    };
    let mut model_config = match config.get("model") {
        None | Some(Value::Null) | Some(Value::String(_)) => Mapping::new(),
        Some(Value::Mapping(value)) => value.clone(),
        _ => return Err(invalid_config()),
    };
    for stale in [
        "name",
        "model",
        "api_key",
        "api",
        "key_env",
        "key_cmd",
        "auth_mode",
        "openai_runtime",
    ] {
        model_config.remove(key(stale));
    }
    for (field, value) in [
        ("default", model),
        ("provider", "custom:cc-switch"),
        ("base_url", base_url),
        ("api_mode", "codex_responses"),
    ] {
        model_config.insert(key(field), key(value));
    }
    root.insert(key("model"), Value::Mapping(model_config));
    let entry = serde_json::json!({"name": PROVIDER, "api": base_url, "api_key": token,
        "transport": "codex_responses", "default_model": model, "discover_models": false});
    let mut providers = mapping(&config, "providers")?;
    providers.insert(
        key(PROVIDER),
        serde_yaml::to_value(entry).map_err(|_| invalid_config())?,
    );
    root.insert(key("providers"), Value::Mapping(providers));
    let legacy = match config.get("custom_providers") {
        None | Some(Value::Null) => vec![],
        Some(Value::Sequence(entries)) => entries
            .iter()
            .filter(|entry| {
                !entry
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.eq_ignore_ascii_case(PROVIDER))
            })
            .cloned()
            .collect(),
        _ => return Err(invalid_config()),
    };
    let entry = serde_json::json!({"name": PROVIDER, "base_url": base_url, "api_key": token,
        "api_mode": "codex_responses", "model": model, "discover_models": false});
    let legacy = legacy
        .into_iter()
        .chain(std::iter::once(
            serde_yaml::to_value(entry).map_err(|_| invalid_config())?,
        ))
        .collect();
    root.insert(key("custom_providers"), Value::Sequence(legacy));
    // Native fallbacks/routing must not bypass the selected CC Switch policy. The
    // original bytes remain in the workspace snapshot and are restored exactly.
    root.insert(key("fallback_providers"), Value::Sequence(vec![]));
    root.remove(key("fallback_model"));
    root.remove(key("provider_routing"));
    serde_yaml::to_string(&Value::Mapping(root))
        .map(String::into_bytes)
        .map_err(|_| invalid_config())
}

pub fn gateway_token(db: &Database) -> Result<String, AppError> {
    let _lock = TOKEN_LOCK.lock()?;
    if let Some(token) = db
        .get_setting(TOKEN_KEY)?
        .filter(|token| !token.trim().is_empty())
    {
        return Ok(token);
    }
    let token = format!("ccs-hermes-{}", uuid::Uuid::new_v4().simple());
    db.set_setting(TOKEN_KEY, &token)?;
    Ok(token)
}

pub fn requires_local_gateway(db: &Database) -> Result<bool, AppError> {
    // Only the workspace's authoritative database binding expresses demand;
    // historical Hermes providers remain inert until explicitly applied.
    let Some(id) = db.get_current_provider("hermes")? else {
        return Ok(false);
    };
    Ok(db
        .get_provider_by_id(&id, "hermes")?
        .is_some_and(|provider| {
            provider
                .settings_config
                .get("ccSwitchWorkspace")
                .and_then(|reference| reference.get("connectionId"))
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| !id.is_empty())
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_yaml::Value;

    fn prepared(existing: Option<&[u8]>) -> Value {
        serde_yaml::from_slice(
            &prepare_config(
                existing,
                "http://127.0.0.1:15721/hermes/v1",
                "local-test-token",
                "primary",
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn generated_configuration_matches_real_hermes_runtime_fixture() {
        let expected: Value =
            serde_yaml::from_str(include_str!("../../tests/fixtures/hermes-workspace.yaml"))
                .unwrap();
        assert_eq!(prepared(None), expected);
    }

    #[test]
    fn named_provider_selects_responses_and_preserves_unrelated_settings() {
        let config = prepared(Some(b"model: old\nterminal:\n  backend: local\nmcp_servers:\n  example:\n    command: test\nproviders:\n  existing:\n    api: https://example.test/v1\n"));
        assert_eq!(config["model"]["default"], "primary");
        assert_eq!(config["model"]["provider"], "custom:cc-switch");
        assert_eq!(
            config["providers"]["cc-switch"]["transport"],
            "codex_responses"
        );
        assert_eq!(
            config["providers"]["cc-switch"]["api_key"],
            "local-test-token"
        );
        assert_eq!(
            config["providers"]["existing"]["api"],
            "https://example.test/v1"
        );
        assert_eq!(config["terminal"]["backend"], "local");
        assert_eq!(config["mcp_servers"]["example"]["command"], "test");
    }

    #[test]
    fn native_fallback_cannot_escape_workspace_and_old_providers_survive() {
        let config = prepared(Some(b"custom_providers:\n  - name: existing\n    base_url: https://example.test\nfallback_providers:\n  - provider: openrouter\n    model: other\nfallback_model:\n  model: other\nprovider_routing:\n  primary: openrouter\n"));
        assert_eq!(config["custom_providers"][0]["name"], "existing");
        assert_eq!(config["custom_providers"][1]["api_mode"], "codex_responses");
        assert!(config["fallback_providers"]
            .as_sequence()
            .unwrap()
            .is_empty());
        assert!(config.get("fallback_model").is_none());
        assert!(config.get("provider_routing").is_none());
    }

    #[test]
    fn malformed_documents_fail_without_overwrite() {
        for input in [
            "[invalid",
            "- list",
            "model: []",
            "providers: []",
            "custom_providers: {}",
        ] {
            assert!(
                prepare_config(
                    Some(input.as_bytes()),
                    "http://127.0.0.1:15721/hermes/v1",
                    "token",
                    "primary"
                )
                .is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn tokens_are_random_and_stable_per_database() {
        let first = Database::memory().unwrap();
        let second = Database::memory().unwrap();
        let token = gateway_token(&first).unwrap();
        assert!(token.len() >= 32);
        assert_eq!(gateway_token(&first).unwrap(), token);
        assert_ne!(gateway_token(&second).unwrap(), token);
    }

    #[test]
    fn empty_database_has_no_gateway_demand() {
        assert!(!requires_local_gateway(&Database::memory().unwrap()).unwrap());
    }

    #[test]
    fn missing_cwd_never_redirects_relative_configuration_to_another_directory() {
        let home = tempfile::tempdir().unwrap();
        let unresolved = resolve_directory(Some("relative-profile"), home.path(), None);
        assert!(require_absolute(unresolved).is_err());
        let absolute = home.path().join("profile");
        assert_eq!(
            require_absolute(resolve_directory(absolute.to_str(), home.path(), None)).unwrap(),
            absolute
        );
        assert_eq!(
            require_absolute(resolve_directory(Some("~/profile"), home.path(), None)).unwrap(),
            absolute
        );
    }
}
