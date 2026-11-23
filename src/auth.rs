use std::time::Duration;

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use axum::{
    extract::{Request, State},
    http::header::AUTHORIZATION,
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
// user_name 供后续审计日志使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: i64,
    pub user_name: String,
    pub jti: String,
    pub exp: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub uid: i64,
    pub name: String,
    /// access | refresh
    pub typ: String,
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
}

pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("密码哈希失败: {e}"))
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

/// 签发 access + refresh 双令牌
pub fn issue_pair(cfg: &AuthConfig, uid: i64, user_name: &str) -> anyhow::Result<TokenPair> {
    Ok(TokenPair {
        access_token: issue(cfg, uid, user_name, "access", cfg.access_ttl_minutes * 60)?,
        refresh_token: issue(
            cfg,
            uid,
            user_name,
            "refresh",
            cfg.refresh_ttl_days * 24 * 3600,
        )?,
    })
}

fn issue(
    cfg: &AuthConfig,
    uid: i64,
    user_name: &str,
    typ: &str,
    ttl_seconds: i64,
) -> anyhow::Result<String> {
    let now = Utc::now().timestamp();
    let claims = Claims {
        uid,
        name: user_name.to_string(),
        typ: typ.to_string(),
        jti: Uuid::new_v4().to_string(),
        iat: now,
        exp: now + ttl_seconds,
    };
    let token = jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(cfg.jwt_secret.as_bytes()),
    )?;
    Ok(token)
}

pub fn decode_token(cfg: &AuthConfig, token: &str) -> Result<Claims, AppError> {
    jsonwebtoken::decode::<Claims>(
        token,
        &DecodingKey::from_secret(cfg.jwt_secret.as_bytes()),
        &Validation::new(Algorithm::HS256),
    )
    .map(|data| data.claims)
    .map_err(|e| AppError::Unauthorized(format!("令牌无效: {e}")))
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
        .ok_or_else(|| AppError::Unauthorized("缺少访问令牌".into()))?;

    let claims = decode_token(&state.config.auth, token)?;
    if claims.typ != "access" {
        return Err(AppError::Unauthorized("令牌类型错误".into()));
    }

    let revoked: Option<bool> = state
        .cache
        .get(&format!("auth:revoked:{}", claims.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Err(AppError::Unauthorized("令牌已失效".into()));
    }

    req.extensions_mut().insert(CurrentUser {
        id: claims.uid,
        user_name: claims.name,
        jti: claims.jti,
        exp: claims.exp,
    });
    Ok(next.run(req).await)
}
