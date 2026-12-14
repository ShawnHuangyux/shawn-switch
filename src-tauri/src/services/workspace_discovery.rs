//! Authenticated, bounded model discovery across gateway protocols.
use super::*;
use std::collections::HashSet;

const MODEL_LIMIT: usize = 1000;
const PAGE_LIMIT: usize = 10;
const BODY_LIMIT: usize = 1024 * 1024;

pub(super) async fn discover(c: &ConnectionRevision) -> Result<ModelDiscovery, AppError> {
    tokio::time::timeout(Duration::from_secs(20), discover_inner(c))
        .await
        .map_err(|_| AppError::Message("模型列表查询超时，请稍后重试".into()))?
}

async fn discover_inner(c: &ConnectionRevision) -> Result<ModelDiscovery, AppError> {
    let base = validate_base_url(&c.base_url)?;
    let local = base.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    let client = if local {
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| AppError::Message("无法创建模型列表请求".into()))?
    } else {
        crate::proxy::http_client::get()
    };
    let mut seen = HashSet::new();
    let mut cursors = HashSet::new();
    let mut models = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..PAGE_LIMIT {
        let mut url = Url::parse(&endpoint(&base, "models"))
            .map_err(|_| AppError::InvalidInput("模型列表地址无效".into()))?;
        if let Some(cursor) = &cursor {
            url.query_pairs_mut().append_pair("after_id", cursor);
        }
        let mut request = client
            .get(url)
            .timeout(Duration::from_secs(8))
            .header("accept-encoding", "identity")
            .bearer_auth(&c.api_key);
        if matches!(c.protocol, Protocol::Messages) {
            request = request
                .header("x-api-key", &c.api_key)
                .header("anthropic-version", "2023-06-01");
        }
        let mut response = request.send().await.map_err(|_| {
            AppError::Message("模型列表查询失败或超时，请检查连接与代理设置".into())
        })?;
        if !response.status().is_success() {
            return Ok(ModelDiscovery {
                models,
                message: Some(format!(
                    "模型列表接口不可用（HTTP {}）；请检查协议、密钥或手动输入模型 ID",
                    response.status()
                )),
            });
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| AppError::Message("模型列表响应中断，请重试".into()))?
        {
            if bytes.len().saturating_add(chunk.len()) > BODY_LIMIT {
                return Err(AppError::Message(
                    "模型列表响应过大，请手动输入模型 ID".into(),
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| {
            AppError::Message("模型列表接口没有返回有效 JSON，请检查连接地址".into())
        })?;
        let Some(data) = body.get("data").and_then(Value::as_array) else {
            return Ok(ModelDiscovery {
                models,
                message: Some("模型列表格式无法识别，可手动输入模型 ID 后验证".into()),
            });
        };
        for id in data
            .iter()
            .filter_map(|v| v.get("id").and_then(Value::as_str))
        {
            let id = id.trim();
            if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
                continue;
            }
            if !seen.insert(id.to_owned()) {
                continue;
            }
            if models.len() == MODEL_LIMIT {
                return Ok(partial(models));
            }
            models.push(id.to_owned());
        }
        if body.get("has_more").and_then(Value::as_bool) != Some(true) {
            let message = models
                .is_empty()
                .then(|| "服务未提供模型列表，可手动输入模型 ID 后验证".into());
            return Ok(ModelDiscovery { models, message });
        }
        let next = body
            .get("last_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 256);
        if !matches!(c.protocol, Protocol::Messages) || next.is_none() {
            return Ok(partial(models));
        }
        let next = next.unwrap().to_owned();
        if !cursors.insert(next.clone()) {
            return Ok(partial(models));
        }
        cursor = Some(next);
    }
    Ok(partial(models))
}

fn partial(models: Vec<String>) -> ModelDiscovery {
    ModelDiscovery {
        models,
        message: Some(
            "已加载部分模型；列表达到查询上限或服务分页不可用，可手动输入其他模型 ID".into(),
        ),
    }
}
