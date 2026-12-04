use std::time::Duration;

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use axum::{
    extract::{Request, State},
    http::{Method, header::AUTHORIZATION},
    middleware::Next,
    response::Response,
};
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::AuthConfig;
use crate::error::AppError;
use crate::state::AppState;

/// 访问令牌携带的身份信息（由中间件注入请求扩展）
#[derive(Debug, Clone)]
pub struct CurrentUser {
    /// 用户主键
    pub id: i64,
    /// 令牌版本：WebSocket 连接建立后按此值复核账号状态
    pub ver: i64,
    /// 令牌唯一标识（撤销时写入撤销表）
    pub jti: String,
    /// 令牌过期时间（秒级 Unix 时间戳）
    pub exp: i64,
}

/// JWT 令牌载荷。
#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    /// 用户主键
    pub uid: i64,
    /// 用户账号名
    pub name: String,
    /// access | refresh
    pub typ: String,
    /// 令牌版本：与用户当前 token_version 不一致即失效
    #[serde(default)]
    pub ver: i64,
    /// 令牌唯一标识（撤销时写入撤销表）
    pub jti: String,
    /// 签发时间（秒级 Unix 时间戳）
    pub iat: i64,
    /// 过期时间（秒级 Unix 时间戳）
    pub exp: i64,
}

/// 登录签发的访问令牌与刷新令牌。
pub struct TokenPair {
    /// 访问令牌
    pub access_token: String,
    /// 刷新令牌
    pub refresh_token: String,
}

/// 以 Argon2 生成密码哈希。
pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("密码哈希失败: {e}"))
}

/// 校验明文密码与哈希是否匹配。
pub fn verify_password(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

/// 签发 access + refresh 双令牌
pub fn issue_pair(
    cfg: &AuthConfig,
    uid: i64,
    user_name: &str,
    token_version: i64,
) -> anyhow::Result<TokenPair> {
    Ok(TokenPair {
        access_token: issue(
            cfg,
            uid,
            user_name,
            "access",
            token_version,
            cfg.access_ttl_minutes * 60,
        )?,
        refresh_token: issue(
            cfg,
            uid,
            user_name,
            "refresh",
            token_version,
            cfg.refresh_ttl_days * 24 * 3600,
        )?,
    })
}

fn issue(
    cfg: &AuthConfig,
    uid: i64,
    user_name: &str,
    typ: &str,
    token_version: i64,
    ttl_seconds: i64,
) -> anyhow::Result<String> {
    let now = Utc::now().timestamp();
    let claims = Claims {
        uid,
        name: user_name.to_string(),
        typ: typ.to_string(),
        ver: token_version,
        jti: Uuid::new_v4().to_string(),
        iat: now,
        exp: now + ttl_seconds,
    };
    let key = EncodingKey::from_secret(cfg.jwt_secret.as_bytes())?;
    let token = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &key)?;
    Ok(token)
}

/// 解析并校验访问令牌，失败时转为未授权错误。
pub fn decode_token(cfg: &AuthConfig, token: &str) -> Result<Claims, AppError> {
    let key = DecodingKey::from_secret(cfg.jwt_secret.as_bytes())
        .map_err(|e| AppError::unauthorized("common.unauthorized", format!("令牌密钥无效: {e}")))?;
    jsonwebtoken::decode::<Claims>(token, &key, &Validation::new(Algorithm::HS256))
        .map(|data| data.claims)
        .map_err(|e| AppError::unauthorized("common.unauthorized", format!("令牌无效: {e}")))
}

/// 将令牌 jti 写入撤销表，直到其自然过期
pub async fn revoke(state: &AppState, jti: &str, exp: i64) -> Result<(), AppError> {
    let ttl = exp - Utc::now().timestamp();
    if ttl > 0 {
        state
            .cache
            .set(
                &format!("auth:revoked:{jti}"),
                &true,
                Duration::from_secs(ttl as u64),
            )
            .await
            .map_err(AppError::Cache)?;
    }
    Ok(())
}

/// 访问令牌守卫：解析 Bearer、校验类型与撤销状态，注入 CurrentUser
pub async fn guard(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let token = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| AppError::unauthorized("auth.token_missing", "缺少访问令牌"))?;

    let claims = decode_token(&state.config.auth, token)?;
    if claims.typ != "access" {
        return Err(AppError::unauthorized(
            "auth.token_type_invalid",
            "令牌类型错误",
        ));
    }

    let revoked: Option<bool> = state
        .cache
        .get(&format!("auth:revoked:{}", claims.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Err(AppError::unauthorized("auth.token_invalid", "令牌已失效"));
    }

    // 账号被删除、停用或令牌版本已提升时，立即失效
    let auth = state
        .repos
        .users
        .auth_state(claims.uid)
        .await?
        .ok_or_else(|| AppError::unauthorized("user.not_found", "用户不存在"))?;
    if auth.status != 1 {
        return Err(AppError::unauthorized(
            "auth.account_disabled",
            "账号已禁用",
        ));
    }
    if claims.ver != auth.token_version {
        return Err(AppError::unauthorized(
            "auth.token_invalid",
            "令牌已失效，请重新登录",
        ));
    }
    // 初始密码未修改时只放行查看本人信息、改密与登出，其余接口一律拒绝
    if auth.must_change_password && !password_change_exempt(req.method(), req.uri().path()) {
        return Err(AppError::forbidden(
            "auth.password_change_required",
            "首次登录须先修改初始密码",
        ));
    }

    let current = CurrentUser {
        id: claims.uid,
        ver: auth.token_version,
        jti: claims.jti,
        exp: claims.exp,
    };
    req.extensions_mut().insert(current.clone());
    let mut response = next.run(req).await;
    // 出口翻译位于更外层，需要从响应扩展读取调用者来限定文件签名范围
    response.extensions_mut().insert(current);
    Ok(response)
}

/// 首次登录强制改密期间仅放行的自助接口。
///
/// 中间件挂在嵌套路由上，路径可能是完整路径或去掉 `/api/v1` 前缀后的路径。
fn password_change_exempt(method: &Method, path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    method == Method::OPTIONS
        || matches!(
            (method.as_str(), path),
            ("GET", "/auth/profile") | ("PUT", "/auth/password") | ("POST", "/auth/logout")
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_change_exemption_is_narrow() {
        assert!(password_change_exempt(&Method::GET, "/api/v1/auth/profile"));
        assert!(password_change_exempt(
            &Method::PUT,
            "/api/v1/auth/password"
        ));
        assert!(password_change_exempt(&Method::POST, "/api/v1/auth/logout"));
        assert!(password_change_exempt(
            &Method::OPTIONS,
            "/api/v1/system/users"
        ));
        assert!(!password_change_exempt(&Method::GET, "/api/v1/auth/routes"));
        assert!(!password_change_exempt(
            &Method::GET,
            "/api/v1/system/users"
        ));
    }
}
