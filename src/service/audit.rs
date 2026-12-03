use std::time::Instant;

use async_trait::async_trait;
use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, Method, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::Value;

use crate::auth::CurrentUser;
use crate::domain::audit::{LoginLogEntry, OperLogEntry};
use crate::domain::user::User;
use crate::error::AppError;
use crate::infra::db::SystemChannel;
use crate::state::AppState;
use crate::utils::redact::{bounded_json, mask_sensitive};

/// 审计入参上限（字节）：只捕获声明长度不超过该值的 JSON 请求体。
const MAX_AUDIT_PARAM_BYTES: usize = 16 * 1024;
/// 审计入参序列化上限（字符）：超出时只保留截断标记。
const MAX_AUDIT_PARAM_CHARS: usize = 4096;

/// 审计接收端：业务与工具实现只依赖写入能力，测试可替换为内存实现。
#[async_trait]
pub trait AuditSink: Send + Sync {
    /// 写入一条操作审计。
    async fn record(&self, entry: OperLogEntry) -> anyhow::Result<()>;
}

/// 审计服务：只暴露写入能力，业务接口与工具实现无法读取日志或改写范围条件。
pub struct AuditService {
    channel: SystemChannel,
}

impl AuditService {
    /// 绑定系统日志写入通道。
    pub fn new(channel: SystemChannel) -> Self {
        Self { channel }
    }

    /// 写入登录日志；部门与操作人取写入时快照。
    pub async fn login(&self, entry: &LoginLogEntry) -> anyhow::Result<()> {
        self.channel.write_login_log(entry).await
    }

    /// 写入操作日志；部门与操作人取写入时快照。
    pub async fn oper(&self, entry: &OperLogEntry) -> anyhow::Result<()> {
        self.channel.write_oper_log(entry).await
    }
}

#[async_trait]
impl AuditSink for AuditService {
    async fn record(&self, entry: OperLogEntry) -> anyhow::Result<()> {
        self.oper(&entry).await
    }
}

/// 生成登录日志快照：部门取用户当前归属，操作人取用户 id。
pub fn login_snapshot(
    user: Option<&User>,
    user_name: &str,
    ip: Option<String>,
    user_agent: Option<String>,
    status: i16,
    message: &str,
) -> LoginLogEntry {
    LoginLogEntry {
        user_id: user.map(|u| u.id),
        user_name: user_name.to_string(),
        dept_id: user.map(|u| u.dept_id),
        ip,
        user_agent,
        status,
        message: Some(message.to_string()),
    }
}

/// 审计中间件：记录写请求的操作人、部门快照与结果；读取请求不记录。
///
/// 必须挂在认证守卫内侧，才能取得 [`CurrentUser`]。
pub async fn record_oper(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    if !is_mutating(&method) {
        return next.run(req).await;
    }

    let path = req.uri().path().to_string();
    // 工具调用由网关写入更完整的审计，避免中间件重复记录
    if path.starts_with("/api/v1/tools/") {
        return next.run(req).await;
    }
    let caller = req.extensions().get::<CurrentUser>().cloned();
    // 写入前捕获入参：仅小体积 JSON 请求，密码类字段脱敏，超长内容只留截断标记
    let (parts, body) = req.into_parts();
    let (body, params) = match capture_params(&parts.headers, body).await {
        Ok(captured) => captured,
        Err(error) => {
            tracing::warn!(error = %error, %path, "读取审计入参失败");
            return AppError::bad_request("common.invalid_param", "请求体读取失败").into_response();
        }
    };
    let started = Instant::now();

    let response = next.run(Request::from_parts(parts, body)).await;
    let (parts, body) = response.into_parts();
    // 响应体均为 JSON，缓冲后可同时把结果回给调用方并解析业务码
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error = %error, path = %path, "审计读取响应体失败");
            return Response::from_parts(parts, Body::empty());
        }
    };
    let result = summarize_result(&bytes);
    let response = Response::from_parts(parts, Body::from(bytes));

    if let Some(caller) = caller {
        match state.repos.users.find_by_id(caller.id).await {
            Ok(Some(user)) => {
                let entry = OperLogEntry {
                    user_id: Some(user.id),
                    dept_id: Some(user.dept_id),
                    module: module_of(&path),
                    action: method.as_str().to_string(),
                    method: Some(method.as_str().to_string()),
                    path: Some(path.clone()),
                    params,
                    result: Some(result),
                    cost_ms: started.elapsed().as_millis() as i64,
                };
                if let Err(error) = state.audit.oper(&entry).await {
                    tracing::error!(error = %error, path = %path, "写入操作日志失败");
                }
            }
            Ok(None) => tracing::warn!(user_id = caller.id, "审计时用户不存在，跳过操作日志"),
            Err(error) => tracing::error!(error = %error, "审计读取用户快照失败"),
        }
    }

    response
}

/// 响应体上限：超出视为异常响应，避免审计缓冲拖垮内存。
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// 捕获写请求入参：仅 JSON 且声明长度在限额内的请求体，其余原样放行。
async fn capture_params(
    headers: &HeaderMap,
    body: Body,
) -> Result<(Body, Option<Value>), axum::Error> {
    if !should_capture_params(headers) {
        return Ok((body, None));
    }
    let bytes = to_bytes(body, MAX_AUDIT_PARAM_BYTES).await?;
    let params = params_preview(&bytes);
    Ok((Body::from(bytes), params))
}

/// 只缓冲长度已知且不超过上限的 JSON 请求体，避免拖慢上传等大请求。
fn should_capture_params(headers: &HeaderMap) -> bool {
    is_json(headers)
        && headers
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<usize>().ok())
            .is_some_and(|len| len <= MAX_AUDIT_PARAM_BYTES)
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"))
}

/// 入参预览：解析失败（空体 / 非 JSON）返回 None；成功则脱敏并限制长度。
fn params_preview(bytes: &[u8]) -> Option<Value> {
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    mask_sensitive(&mut value);
    Some(bounded_json(&value, MAX_AUDIT_PARAM_CHARS))
}

fn is_mutating(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

/// 模块名取 `/api/v1/<module>/...` 的第一段。
fn module_of(path: &str) -> String {
    path.trim_start_matches('/')
        .strip_prefix("api/v1/")
        .and_then(|rest| rest.split('/').next())
        .filter(|segment| !segment.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

/// 审计结果：成功记业务码，失败记「业务码: 消息」。
fn summarize_result(body: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return "unparsable".to_string();
    };
    let code = value.get("code").and_then(Value::as_u64).unwrap_or(0);
    if code == 200 {
        return "200".to_string();
    }
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let message: String = message.chars().take(200).collect();
    if message.is_empty() {
        code.to_string()
    } else {
        format!("{code}: {message}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_write_methods_are_audited() {
        assert!(is_mutating(&Method::POST));
        assert!(is_mutating(&Method::PUT));
        assert!(is_mutating(&Method::DELETE));
        assert!(!is_mutating(&Method::GET));
        assert!(!is_mutating(&Method::HEAD));
    }

    #[test]
    fn params_are_masked_and_limited_to_small_json_bodies() {
        let preview = params_preview(br#"{"password":"x","name":"n"}"#).expect("应解析入参");
        assert_eq!(preview["password"], "***");
        assert_eq!(preview["name"], "n");
        assert!(params_preview(b"").is_none());
        assert!(params_preview(b"not-json").is_none());

        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        );
        headers.insert(
            header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("32"),
        );
        assert!(should_capture_params(&headers));

        headers.insert(
            header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("1048576"),
        );
        assert!(!should_capture_params(&headers));

        let mut form = HeaderMap::new();
        form.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data"),
        );
        form.insert(
            header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("32"),
        );
        assert!(!should_capture_params(&form));
    }

    #[test]
    fn module_is_first_segment_after_version_prefix() {
        assert_eq!(module_of("/api/v1/system/users/1/status"), "system");
        assert_eq!(module_of("/api/v1/logs/login"), "logs");
        assert_eq!(module_of("/api/v1"), "unknown");
        assert_eq!(module_of("/health"), "unknown");
    }

    #[test]
    fn result_keeps_success_code_and_failure_message() {
        assert_eq!(
            summarize_result(br#"{"code":200,"message":"ok","data":null}"#),
            "200"
        );
        assert_eq!(
            summarize_result(
                "{\"code\":403,\"message\":\"无权执行该操作\",\"data\":null}".as_bytes()
            ),
            "403: 无权执行该操作"
        );
        assert_eq!(summarize_result(b"not-json"), "unparsable");
    }

    #[test]
    fn login_snapshot_freezes_department_and_operator() {
        let user = User {
            id: 7,
            dept_id: 3,
            post_id: None,
            user_name: "alice".into(),
            password_hash: "x".into(),
            nickname: None,
            avatar: None,
            gender: None,
            email: None,
            tel: None,
            status: 1,
            must_change_password: false,
            remark: None,
            create_by: None,
            create_time: chrono::Utc::now(),
            update_by: None,
            update_time: chrono::Utc::now(),
        };
        let entry = login_snapshot(Some(&user), "alice", None, None, 1, "登录成功");
        assert_eq!(entry.user_id, Some(7));
        assert_eq!(entry.dept_id, Some(3));

        let failed = login_snapshot(None, "ghost", None, None, 0, "用户不存在");
        assert_eq!(failed.user_id, None);
        assert_eq!(failed.dept_id, None);
    }
}
