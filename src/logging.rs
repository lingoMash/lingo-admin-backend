use std::net::SocketAddr;
use std::time::Instant;

use axum::{
    body::{Body, to_bytes},
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::Value;
use tracing::Instrument;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use crate::config::LogConfig;
use crate::error::AppError;
use crate::state::AppState;

/// 请求标识头：客户端可传入，缺失或非法时由服务端生成。
pub const HEADER_REQUEST_ID: &str = "x-request-id";
/// 接受的请求标识最大长度：限制超长头导致日志膨胀。
const MAX_REQUEST_ID_CHARS: usize = 64;

/// 请求体日志上限（字节）：仅缓冲声明长度不超过该值的 JSON 请求体。
const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024;
/// 响应体日志上限（字节）：与审计缓冲保持一致，超出时放弃响应体日志。
const MAX_RESPONSE_BODY_BYTES: usize = 2 * 1024 * 1024;

/// 初始化日志：级别取 `log.level`，留空时按模式取默认；配置 `log.path` 时同时写入按天滚动的文件。
///
/// 返回的文件守卫需在进程存活期间持有，否则非阻塞写入线程会提前退出。
pub fn init(config: &LogConfig) -> anyhow::Result<Option<WorkerGuard>> {
    let level = config
        .level
        .as_deref()
        .map(str::trim)
        .filter(|level| !level.is_empty())
        .unwrap_or(config.mode.default_level());
    // async-nats 在 debug 级别会打印含账号密码的连接串，统一压制到 info，避免凭据落日志
    let filter = EnvFilter::try_new(format!("{level},async_nats=info"))
        .map_err(|error| anyhow::anyhow!("日志级别非法（log.level = {level}）: {error}"))?;
    let registry = tracing_subscriber::registry().with(filter);
    let path = config
        .path
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty());

    let guard = match path {
        Some(dir) => {
            std::fs::create_dir_all(dir)
                .map_err(|error| anyhow::anyhow!("创建日志目录 {dir} 失败: {error}"))?;
            let (writer, guard) =
                tracing_appender::non_blocking(tracing_appender::rolling::daily(dir, "app.log"));
            // 文件日志不带 ANSI 颜色，控制台保持默认格式，两者共用同一级别过滤
            registry
                .with(fmt::layer().with_ansi(false).with_writer(writer))
                .with(fmt::layer())
                .init();
            Some(guard)
        }
        None => {
            registry.with(fmt::layer()).init();
            None
        }
    };
    tracing::info!(
        mode = ?config.mode,
        level = %level,
        path = %path.unwrap_or("-"),
        "日志初始化完成"
    );
    Ok(guard)
}

/// 请求标识中间件：透传合法客户端 `x-request-id`，否则生成 UUID；
/// 同时写入请求 / 响应头，并作为 tracing span 字段贯穿下游日志。
pub async fn request_id(mut req: Request, next: Next) -> Response {
    let request_id = request_id_of(req.headers());
    let method = req.method().clone();
    let uri = req.uri().to_string();
    let span = tracing::info_span!(
        "http_request",
        request_id = %request_id,
        %method,
        %uri,
    );
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        req.headers_mut()
            .insert(HeaderName::from_static(HEADER_REQUEST_ID), value);
    }
    let mut response = next.run(req).instrument(span).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(HEADER_REQUEST_ID), value);
    }
    response
}

/// 取请求标识：合法则复用，否则生成新 UUID。
fn request_id_of(headers: &HeaderMap) -> String {
    headers
        .get(HEADER_REQUEST_ID)
        .and_then(|value| value.to_str().ok())
        .and_then(normalize_request_id)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
}

/// 校验客户端传入的标识：只允许字母、数字与 `- _ .`，避免日志注入与超长头。
fn normalize_request_id(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > MAX_REQUEST_ID_CHARS {
        return None;
    }
    let valid = value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
    valid.then(|| value.to_string())
}

/// HTTP 请求 / 响应日志中间件：仅 debug 模式输出，prod 模式直接放行。
pub async fn http_access(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if !state.config.log.mode.is_debug() {
        return next.run(req).await;
    }

    let started = Instant::now();
    let method = req.method().clone();
    let uri = req.uri().to_string();
    let remote = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.to_string());

    let (parts, body) = req.into_parts();
    let (body, request_body) = match buffer_request_body(&parts.headers, body).await {
        Ok(buffered) => buffered,
        Err(error) => {
            // 请求体已在读取时消费，无法再交给处理器
            tracing::warn!(error = %error, %method, %uri, "读取请求体失败");
            return AppError::bad_request("common.invalid_param", "请求体读取失败").into_response();
        }
    };
    tracing::debug!(
        %method,
        %uri,
        remote = %remote.as_deref().unwrap_or("-"),
        body = %request_body.as_deref().unwrap_or("-"),
        "请求"
    );

    let response = next.run(Request::from_parts(parts, body)).await;
    let status = response.status();
    let elapsed_ms = started.elapsed().as_millis();

    let (parts, body) = response.into_parts();
    let (body, response_body) = if is_json(&parts.headers) {
        match to_bytes(body, MAX_RESPONSE_BODY_BYTES).await {
            Ok(bytes) => {
                let preview = preview_body(&bytes);
                (Body::from(bytes), Some(preview))
            }
            Err(error) => {
                tracing::warn!(error = %error, %method, %uri, "读取响应体失败，跳过响应体日志");
                (Body::empty(), None)
            }
        }
    } else {
        (body, None)
    };
    tracing::debug!(
        %method,
        %uri,
        status = status.as_u16(),
        elapsed_ms,
        body = %response_body.as_deref().unwrap_or("-"),
        "返回"
    );

    Response::from_parts(parts, body)
}

/// 缓冲请求体并生成脱敏预览；不满足条件时原样放行，不读取请求体。
async fn buffer_request_body(
    headers: &HeaderMap,
    body: Body,
) -> Result<(Body, Option<String>), axum::Error> {
    if !should_buffer_request_body(headers) {
        return Ok((body, None));
    }
    let bytes = to_bytes(body, MAX_REQUEST_BODY_BYTES).await?;
    let preview = preview_body(&bytes);
    Ok((Body::from(bytes), Some(preview)))
}

/// 只缓冲长度已知且不超过上限的 JSON 请求体，避免拖慢上传等大请求。
fn should_buffer_request_body(headers: &HeaderMap) -> bool {
    is_json(headers)
        && headers
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<usize>().ok())
            .is_some_and(|len| len <= MAX_REQUEST_BODY_BYTES)
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"))
}

/// 生成请求 / 响应体预览：JSON 脱敏后输出，无法解析时按原文输出。
fn preview_body(bytes: &[u8]) -> String {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(mut value) => {
            mask_sensitive(&mut value);
            value.to_string()
        }
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// 脱敏：键名包含 password / token / secret 的字段统一替换为 `***`。
fn mask_sensitive(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if is_sensitive_key(key) {
                    *child = Value::String("***".to_string());
                } else {
                    mask_sensitive(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(mask_sensitive),
        _ => {}
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["password", "token", "secret"]
        .iter()
        .any(|marker| key.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn masks_password_token_and_secret_fields() {
        let mut value = serde_json::json!({
            "userName": "admin",
            "password": "admin123",
            "refreshToken": "jwt",
            "nested": { "secretKey": "s3cr3t", "keep": "ok" },
        });
        mask_sensitive(&mut value);
        assert_eq!(value["userName"], "admin");
        assert_eq!(value["password"], "***");
        assert_eq!(value["refreshToken"], "***");
        assert_eq!(value["nested"]["secretKey"], "***");
        assert_eq!(value["nested"]["keep"], "ok");
    }

    #[test]
    fn json_bodies_are_previewed_and_masked() {
        let preview = preview_body(br#"{"password":"x","name":"n"}"#);
        assert!(preview.contains(r#""password":"***""#));
        assert!(preview.contains(r#""name":"n""#));
    }

    #[test]
    fn only_bounded_json_requests_are_buffered() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("32"));
        assert!(should_buffer_request_body(&headers));

        headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("1048576"));
        assert!(!should_buffer_request_body(&headers));

        let mut form = HeaderMap::new();
        form.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("multipart/form-data"),
        );
        form.insert(header::CONTENT_LENGTH, HeaderValue::from_static("32"));
        assert!(!should_buffer_request_body(&form));
    }

    #[test]
    fn keeps_valid_request_ids_and_replaces_invalid_ones() {
        assert_eq!(
            normalize_request_id("abc-123_X.9"),
            Some("abc-123_X.9".into())
        );
        assert_eq!(normalize_request_id("  trim-me  "), Some("trim-me".into()));
        assert_eq!(normalize_request_id(""), None);
        assert_eq!(normalize_request_id("bad id"), None);
        assert_eq!(normalize_request_id("line\nbreak"), None);
        assert_eq!(
            normalize_request_id(&"a".repeat(MAX_REQUEST_ID_CHARS + 1)),
            None
        );

        let mut headers = HeaderMap::new();
        headers.insert(
            HEADER_REQUEST_ID,
            HeaderValue::from_static("client-trace-1"),
        );
        assert_eq!(request_id_of(&headers), "client-trace-1");

        headers.insert(HEADER_REQUEST_ID, HeaderValue::from_static("bad id"));
        assert_ne!(request_id_of(&headers), "bad id");
    }

    #[test]
    fn configured_path_receives_daily_log_file() {
        let dir = std::env::temp_dir().join(format!("lingo-log-{}", uuid::Uuid::new_v4()));
        let config = LogConfig {
            mode: crate::config::LogMode::Debug,
            level: Some("info".to_string()),
            path: Some(dir.to_string_lossy().into_owned()),
        };
        let guard = init(&config).expect("初始化日志失败");
        tracing::info!("file logging probe");
        drop(guard);

        let content = std::fs::read_dir(&dir)
            .expect("日志目录不存在")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("app.log"))
            .map(|entry| std::fs::read_to_string(entry.path()).unwrap_or_default())
            .collect::<String>();
        assert!(content.contains("file logging probe"));

        std::fs::remove_dir_all(&dir).ok();
    }
}
