//! Bounded validation probes. Success requires model text and a completed
//! response; a partial streamed answer is not proof of a healthy model route.
use super::{endpoint, validate_base_url, ConnectionRevision, Protocol};
use reqwest::redirect::Policy;
use serde_json::{json, Value};
use std::time::Duration;

const OUTPUT_BUDGET: u64 = 1024;
const RETRY_OUTPUT_BUDGET: u64 = 4096;
const RESPONSE_LIMIT: usize = 256 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
type ProbeResult = (bool, String, String);

fn failed(code: &str, message: &str) -> ProbeResult {
    (false, code.into(), message.into())
}
fn success() -> ProbeResult {
    (
        true,
        "VALID".into(),
        "文本及认证验证通过；工具调用、图片和客户端真实回答尚未验证".into(),
    )
}
fn nonempty(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}
fn blocks_have_text(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|items| {
        items.iter().any(|item| {
            matches!(
                item.get("type").and_then(Value::as_str),
                Some("text" | "output_text") | None
            ) && nonempty(item.get("text"))
        })
    })
}
fn response_has_text(value: &Value) -> bool {
    nonempty(value.get("output_text"))
        || value
            .get("output")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| blocks_have_text(item.get("content")))
            })
}
fn text_in(value: &Value, protocol: &Protocol) -> bool {
    match protocol {
        Protocol::Messages => {
            blocks_have_text(value.get("content"))
                || (value.get("type").and_then(Value::as_str) == Some("content_block_delta")
                    && nonempty(value.pointer("/delta/text")))
        }
        Protocol::Chat => value
            .get("choices")
            .and_then(Value::as_array)
            .is_some_and(|choices| {
                choices.iter().any(|choice| {
                    nonempty(choice.pointer("/delta/content"))
                        || nonempty(choice.pointer("/message/content"))
                        || blocks_have_text(choice.pointer("/message/content"))
                })
            }),
        Protocol::Responses => {
            response_has_text(value)
                || value.get("response").is_some_and(response_has_text)
                || (value.get("type").and_then(Value::as_str) == Some("response.output_text.delta")
                    && nonempty(value.get("delta")))
        }
    }
}
fn semantic_error(value: &Value) -> Option<ProbeResult> {
    let response = value.get("response").unwrap_or(value);
    let kind = value.get("type").and_then(Value::as_str);
    let status = response.get("status").and_then(Value::as_str);
    let output_limited = response
        .pointer("/incomplete_details/reason")
        .and_then(Value::as_str)
        == Some("max_output_tokens")
        || value.get("stop_reason").and_then(Value::as_str) == Some("max_tokens")
        || value.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("max_tokens")
        || value
            .get("choices")
            .and_then(Value::as_array)
            .is_some_and(|choices| {
                choices
                    .iter()
                    .any(|c| c.get("finish_reason").and_then(Value::as_str) == Some("length"))
            });
    if output_limited {
        return Some(failed(
            "OUTPUT_LIMIT_REACHED",
            "模型输出预算已耗尽，未完整完成验证；请稍后重试或选择其他模型",
        ));
    }
    let content_filtered = value
        .get("choices")
        .and_then(Value::as_array)
        .is_some_and(|choices| {
            choices
                .iter()
                .any(|c| c.get("finish_reason").and_then(Value::as_str) == Some("content_filter"))
        });
    if content_filtered
        || matches!(
            kind,
            Some("error" | "response.failed" | "response.incomplete")
        )
        || matches!(status, Some("failed" | "incomplete" | "cancelled"))
        || value.get("error").is_some_and(|v| !v.is_null())
        || response.get("error").is_some_and(|v| !v.is_null())
    {
        return Some(failed(
            "MODEL_RESPONSE_ERROR",
            "模型服务返回错误或未完成响应，请检查模型权限及服务状态",
        ));
    }
    None
}
fn completed(value: &Value, protocol: &Protocol) -> bool {
    match protocol {
        Protocol::Messages => value.get("type").and_then(Value::as_str) == Some("message_stop"),
        Protocol::Chat => value
            .get("choices")
            .and_then(Value::as_array)
            .is_some_and(|choices| {
                choices.iter().any(|c| {
                    c.get("finish_reason")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty())
                })
            }),
        Protocol::Responses => {
            value.get("type").and_then(Value::as_str) == Some("response.completed")
        }
    }
}

#[derive(Default)]
struct StreamState {
    text_seen: bool,
    terminal_seen: bool,
}
impl StreamState {
    fn event(&mut self, event: &str, protocol: &Protocol) -> Result<(), ProbeResult> {
        let data = event
            .lines()
            .filter_map(|line| line.strip_prefix("data:").map(str::trim_start))
            .collect::<Vec<_>>()
            .join("\n");
        if data == "[DONE]" {
            self.terminal_seen |= matches!(protocol, Protocol::Chat);
            return Ok(());
        }
        if data.is_empty() {
            return Ok(());
        }
        let value: Value = serde_json::from_str(&data)
            .map_err(|_| failed("PROTOCOL_INVALID", "验证响应包含无法识别的流事件"))?;
        if let Some(error) = semantic_error(&value) {
            return Err(error);
        }
        self.text_seen |= text_in(&value, protocol);
        self.terminal_seen |= completed(&value, protocol);
        Ok(())
    }
    fn result(&self) -> ProbeResult {
        if self.terminal_seen && self.text_seen {
            success()
        } else if !self.terminal_seen {
            failed(
                "STREAM_INCOMPLETE",
                "模型流响应中断或缺少完成标记，不能视为验证成功",
            )
        } else {
            failed("PROTOCOL_INVALID", "服务未返回模型文本，不能视为验证成功")
        }
    }
}

pub(super) async fn probe_connection(
    c: &ConnectionRevision,
    model: &str,
    local: Option<(&str, &str)>,
) -> ProbeResult {
    probe_with_budget(c, model, local, PROBE_TIMEOUT).await
}
pub(super) async fn probe_connection_with_effort(
    c: &ConnectionRevision,
    model: &str,
    effort: &str,
) -> ProbeResult {
    match tokio::time::timeout(PROBE_TIMEOUT, probe_inner(c, model, None, Some(effort))).await {
        Ok(result) => result,
        Err(_) => failed("VALIDATION_TIMEOUT", "模型验证超时，请检查网络或稍后重试"),
    }
}
async fn probe_with_budget(
    c: &ConnectionRevision,
    model: &str,
    local: Option<(&str, &str)>,
    budget: Duration,
) -> ProbeResult {
    match tokio::time::timeout(budget, probe_inner(c, model, local, None)).await {
        Ok(result) => result,
        Err(_) => failed("VALIDATION_TIMEOUT", "模型验证超时，请检查网络或稍后重试"),
    }
}

async fn probe_inner(
    c: &ConnectionRevision,
    model: &str,
    local: Option<(&str, &str)>,
    effort: Option<&str>,
) -> ProbeResult {
    let (base, protocol, key) = match local {
        Some((url, key)) => (url, Protocol::Messages, key),
        None => (c.base_url.as_str(), c.protocol.clone(), c.api_key.as_str()),
    };
    let base = match validate_base_url(base) {
        Ok(base) => base,
        Err(_) => return failed("INVALID_URL", "公司连接地址无效"),
    };
    let (suffix, mut body) = probe_payload(&protocol, model);
    let client = match probe_client(&base) {
        Ok(client) => client,
        Err(result) => return result,
    };
    if let Some(effort) = effort {
        match protocol {
            Protocol::Responses => {
                body["reasoning"] = json!({"effort": effort});
                body["max_output_tokens"] = json!(RETRY_OUTPUT_BUDGET);
            }
            Protocol::Chat => {
                body["reasoning_effort"] = json!(effort);
                body["max_tokens"] = json!(RETRY_OUTPUT_BUDGET);
            }
            Protocol::Messages => {}
        }
    }
    let mut transient_retried = false;
    let mut token_parameter_retried = false;
    // Explicit effort must exercise thinking on the first request. In
    // particular, the Anthropic bridge disables it for budgets below 2048.
    let mut budget_retried = effort.is_some() && !matches!(protocol, Protocol::Messages);
    loop {
        let mut response = match send_probe(&client, &base, suffix, &protocol, key, &body).await {
            Ok(response) => response,
            Err(result) => return result,
        };
        if !transient_retried && matches!(response.status().as_u16(), 429 | 500 | 502 | 503 | 504) {
            transient_retried = true;
            let Some(delay) =
                retry_delay_at(response.headers().get("retry-after"), chrono::Utc::now())
            else {
                return status_error(response.status().as_u16()).expect("transient HTTP failure");
            };
            drop(response);
            tokio::time::sleep(delay).await;
            continue;
        }
        if !token_parameter_retried
            && matches!(protocol, Protocol::Chat)
            && response.status().as_u16() == 400
            && explicit_completion_token_compatibility(&mut response).await
        {
            token_parameter_retried = true;
            let budget = body
                .as_object_mut()
                .unwrap()
                .remove("max_tokens")
                .unwrap_or(json!(OUTPUT_BUDGET));
            body["max_completion_tokens"] = budget;
            continue;
        }
        if let Some(error) = status_error(response.status().as_u16()) {
            return error;
        }
        let result = read_probe_response(response, &protocol).await;
        if !budget_retried && result.1 == "OUTPUT_LIMIT_REACHED" {
            budget_retried = true;
            let field = match protocol {
                Protocol::Responses => "max_output_tokens",
                Protocol::Chat if body.get("max_completion_tokens").is_some() => {
                    "max_completion_tokens"
                }
                _ => "max_tokens",
            };
            body[field] = json!(RETRY_OUTPUT_BUDGET);
            continue;
        }
        return result;
    }
}

fn retry_delay_at(
    header: Option<&http::HeaderValue>,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<Duration> {
    let Some(header) = header else {
        return Some(Duration::from_millis(250));
    };
    let value = header.to_str().ok()?.trim();
    let delay = if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        Duration::from_secs(value.parse::<u64>().ok()?)
    } else {
        let date = chrono::DateTime::parse_from_rfc2822(value)
            .ok()?
            .with_timezone(&chrono::Utc);
        date.signed_duration_since(now)
            .to_std()
            .unwrap_or(Duration::ZERO)
    };
    // Respect server cooldowns. A long or unparseable cooldown is a reason
    // to stop, never permission to send an earlier retry.
    (delay <= Duration::from_secs(2)).then_some(delay)
}

fn status_error(status: u16) -> Option<ProbeResult> {
    if !(200..300).contains(&status) {
        let (code, message) = match status {
            401 => ("KEY_REJECTED", "Key 被拒绝"),
            403 => (
                "QUOTA_OR_POLICY_DENIED",
                "公司服务拒绝权限或策略；不代表余额不足",
            ),
            429 => ("RATE_LIMITED", "请求限流，请稍后再试"),
            402 => ("QUOTA_OR_POLICY_DENIED", "公司额度或策略拒绝请求"),
            300..=399 => ("REDIRECT_REJECTED", "为防止凭据泄漏，不自动跟随跳转"),
            _ => ("MODEL_UNAVAILABLE", "模型或协议未通过，请检查公司接入说明"),
        };
        return Some(failed(code, message));
    }
    None
}
async fn read_probe_response(mut response: reqwest::Response, protocol: &Protocol) -> ProbeResult {
    let mut streaming = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let mut bytes = Vec::new();
    let mut consumed = 0usize;
    let mut state = StreamState::default();
    loop {
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) if e.is_timeout() => {
                return failed("VALIDATION_TIMEOUT", "等待模型响应超时，请稍后重试")
            }
            Err(_) => return failed("STREAM_INTERRUPTED", "验证响应读取中断，请检查网络后重试"),
        };
        if bytes.len() + chunk.len() > RESPONSE_LIMIT {
            return failed("RESPONSE_LIMIT", "验证响应超出安全预算");
        }
        bytes.extend_from_slice(&chunk);
        if !streaming {
            let prefix = String::from_utf8_lossy(&bytes);
            streaming = prefix.trim_start().starts_with("data:")
                || prefix.trim_start().starts_with("event:")
                || prefix.trim_start().starts_with(':');
        }
        if streaming {
            // Process only complete SSE events, including CRLF framing. An
            // unfinished final data line is deliberately not a completed event.
            while let Some((end, separator_len)) = next_event(&bytes[consumed..]) {
                let event = String::from_utf8_lossy(&bytes[consumed..consumed + end]);
                if let Err(error) = state.event(&event, protocol) {
                    return error;
                }
                consumed += end + separator_len;
            }
            if state.terminal_seen {
                return state.result();
            }
        }
    }
    // Some gateways ignore stream=true and retain the SSE content type while
    // returning one complete JSON document. Preserve that working fallback.
    if streaming && (consumed > 0 || serde_json::from_slice::<Value>(&bytes).is_err()) {
        return state.result();
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) => {
            if let Some(error) = semantic_error(&value) {
                return error;
            }
            if explicitly_unfinished_json(&value, protocol) {
                return failed(
                    "MODEL_RESPONSE_ERROR",
                    "模型服务返回未完成响应，不能视为验证成功",
                );
            }
            if text_in(&value, protocol) {
                success()
            } else {
                failed(
                    "PROTOCOL_INVALID",
                    "服务没有返回可识别的模型文本，不能视为验证成功",
                )
            }
        }
        Err(_) => failed(
            "PROTOCOL_INVALID",
            "服务没有返回可识别的模型响应，不能视为验证成功",
        ),
    }
}

fn explicitly_unfinished_json(value: &Value, protocol: &Protocol) -> bool {
    match protocol {
        Protocol::Responses => matches!(
            value
                .get("response")
                .unwrap_or(value)
                .get("status")
                .and_then(Value::as_str),
            Some("in_progress" | "queued")
        ),
        Protocol::Messages => value.get("stop_reason").is_some_and(Value::is_null),
        Protocol::Chat => value
            .get("choices")
            .and_then(Value::as_array)
            .is_some_and(|choices| {
                choices
                    .iter()
                    .any(|choice| choice.get("finish_reason").is_some_and(Value::is_null))
            }),
    }
}
fn next_event(bytes: &[u8]) -> Option<(usize, usize)> {
    let lf = bytes.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

async fn send_probe(
    client: &reqwest::Client,
    base: &url::Url,
    suffix: &str,
    protocol: &Protocol,
    key: &str,
    body: &Value,
) -> Result<reqwest::Response, ProbeResult> {
    let mut request = client
        .post(endpoint(base, suffix))
        .timeout(PROBE_TIMEOUT)
        .header("accept-encoding", "identity")
        .bearer_auth(key)
        .json(body);
    if matches!(protocol, Protocol::Messages) {
        request = request
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01");
    }
    request.send().await.map_err(|e| {
        if e.is_timeout() {
            failed("VALIDATION_TIMEOUT", "模型验证超时，请检查网络或稍后重试")
        } else {
            failed("NETWORK_UNREACHABLE", "网络不可达，请检查公司连接")
        }
    })
}

async fn explicit_completion_token_compatibility(response: &mut reqwest::Response) -> bool {
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if bytes.len() + chunk.len() <= 16 * 1024 => {
                bytes.extend_from_slice(&chunk)
            }
            Ok(None) => break,
            _ => return false,
        }
    }
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let error = value.get("error").unwrap_or(&value);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let targets_max_tokens = match error.get("param").filter(|param| !param.is_null()) {
        Some(param) => param.as_str() == Some("max_tokens"),
        None => message.contains("max_tokens"),
    };
    let unsupported = error.get("code").and_then(Value::as_str) == Some("unsupported_parameter")
        || message.contains("unsupported")
        || message.contains("not supported");
    unsupported && targets_max_tokens && message.contains("max_completion_tokens")
}

fn probe_payload(protocol: &Protocol, model: &str) -> (&'static str, Value) {
    match protocol {
        Protocol::Messages => (
            "messages",
            json!({"model":model,"max_tokens":OUTPUT_BUDGET,"stream":true,"messages":[{"role":"user","content":"Reply OK"}]}),
        ),
        Protocol::Chat => (
            "chat/completions",
            json!({"model":model,"max_tokens":OUTPUT_BUDGET,"stream":true,"messages":[{"role":"user","content":"Reply OK"}]}),
        ),
        Protocol::Responses => (
            "responses",
            json!({"model":model,"max_output_tokens":OUTPUT_BUDGET,"stream":true,"input":"Reply OK"}),
        ),
    }
}
fn probe_client(base: &url::Url) -> Result<reqwest::Client, ProbeResult> {
    let loopback = match base.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    if loopback {
        match reqwest::Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .build()
        {
            Ok(client) => Ok(client),
            Err(_) => Err(failed("NETWORK_UNREACHABLE", "无法创建验证请求")),
        }
    } else {
        Ok(crate::proxy::http_client::get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_completion_requires_text_for_all_protocols() {
        for (protocol, first, end) in [
            (
                Protocol::Chat,
                r#"data: {"choices":[{"delta":{"content":"OK"}}]}"#,
                r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            ),
            (
                Protocol::Messages,
                r#"data: {"type":"content_block_delta","delta":{"text":"OK"}}"#,
                r#"data: {"type":"message_stop"}"#,
            ),
            (
                Protocol::Responses,
                r#"data: {"type":"response.output_text.delta","delta":"OK"}"#,
                r#"data: {"type":"response.completed","response":{"status":"completed"}}"#,
            ),
        ] {
            let mut empty = StreamState::default();
            empty.event(end, &protocol).unwrap();
            assert!(!empty.result().0);
            let mut state = StreamState::default();
            state.event(first, &protocol).unwrap();
            assert!(!state.result().0);
            state.event(end, &protocol).unwrap();
            assert!(state.result().0);
        }
    }

    #[test]
    fn sse_framing_supports_crlf_comments_and_rejects_invalid_json() {
        assert_eq!(next_event(b"data: {}\r\n\r\n"), Some((8, 4)));
        assert_eq!(next_event(b"data: {}\n\n"), Some((8, 2)));
        assert_eq!(next_event(b"data: {}"), None);
        let mut state = StreamState::default();
        state.event(": keepalive", &Protocol::Chat).unwrap();
        assert!(state.event("data: invalid", &Protocol::Chat).is_err());
        state.event("data: [DONE]", &Protocol::Chat).unwrap();
        assert!(!state.result().0);
    }

    #[test]
    fn json_error_statuses_never_count_as_valid_text() {
        for value in [
            json!({"error":{"message":"secret"},"output_text":"partial"}),
            json!({"status":"failed","output_text":"partial"}),
            json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output_text":"partial"}),
        ] {
            assert!(semantic_error(&value).is_some());
        }
        assert!(!text_in(
            &json!({"content":[{"type":"thinking","text":"reasoning only"}]}),
            &Protocol::Messages
        ));
        assert!(!text_in(
            &json!({"choices":[{"message":{"content":"  "}}]}),
            &Protocol::Chat
        ));
    }

    #[tokio::test]
    async fn retry_and_stream_share_one_overall_timeout() {
        use axum::{routing::post, Router};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let capture = calls.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new().fallback(post(move || {
            let capture = capture.clone();
            async move {
                if capture.fetch_add(1, Ordering::SeqCst) == 0 {
                    (axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({"error":{"code":"unsupported_parameter","param":"max_tokens","message":"use max_completion_tokens"}})))
                } else {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    (axum::http::StatusCode::OK, axum::Json(json!({"choices":[{"message":{"content":"OK"}}]})))
                }
            }
        }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let c = ConnectionRevision {
            revision: 1,
            base_url: format!("http://{address}/v1"),
            api_key: "fixture-key".into(),
            protocol: Protocol::Chat,
        };
        let started = std::time::Instant::now();
        let result = probe_with_budget(&c, "model", None, Duration::from_millis(80)).await;
        server.abort();
        assert_eq!(result.1, "VALIDATION_TIMEOUT");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[tokio::test]
    async fn transient_backoff_uses_the_same_total_timeout() {
        use axum::{routing::post, Router};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new().fallback(post(|| async {
            (
                http::StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", "1")],
                "temporary",
            )
        }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let c = ConnectionRevision {
            revision: 1,
            base_url: format!("http://{address}/v1"),
            api_key: "fixture".into(),
            protocol: Protocol::Responses,
        };
        let started = std::time::Instant::now();
        let result = probe_with_budget(&c, "model", None, Duration::from_millis(80)).await;
        server.abort();
        assert_eq!(result.1, "VALIDATION_TIMEOUT");
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[test]
    fn retry_after_preserves_server_cooldowns_and_rejects_ambiguous_values() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-29T10:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(retry_delay_at(None, now), Some(Duration::from_millis(250)));
        for (value, expected) in [
            ("0", Some(Duration::ZERO)),
            ("1", Some(Duration::from_secs(1))),
            ("2", Some(Duration::from_secs(2))),
            ("3", None),
            ("18446744073709551616", None),
            (
                "Thu, 29 Oct 2026 10:00:01 GMT",
                Some(Duration::from_secs(1)),
            ),
            ("Thu, 29 Oct 2026 10:00:03 GMT", None),
            ("Thu, 29 Oct 2026 09:59:59 GMT", Some(Duration::ZERO)),
            ("invalid", None),
            ("", None),
            ("-1", None),
        ] {
            let header = http::HeaderValue::from_str(value).unwrap();
            assert_eq!(retry_delay_at(Some(&header), now), expected, "{value}");
        }
        let invalid_encoding = http::HeaderValue::from_bytes(&[0xff]).unwrap();
        assert_eq!(retry_delay_at(Some(&invalid_encoding), now), None);
    }
}
