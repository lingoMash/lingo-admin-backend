//! 手动消息推送：管理端联调实时通道与通知中心时，按类型向在线连接下发消息。
//!
//! 只允许服务端主动下发类子分类；连接生命周期消息（ready / ping）与客户端上行消息
//! 不在此开放，避免手动推送破坏连接状态。

use serde::Deserialize;
use serde_json::Value;

use super::protocol::{self, Envelope};
use crate::error::AppError;

/// 推送工具名：仅超级管理员可用（`super_only`）。
pub const PUSH_TOOL: &str = "ws.push";

/// 推送范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PushScope {
    /// 全部在线连接
    All,
    /// 指定用户的全部在线连接
    User,
}

/// 手动推送入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushRequest {
    pub scope: PushScope,
    /// 指定用户时必填；兼容字符串与数字
    #[serde(
        default,
        deserialize_with = "crate::shared::id_json::deserialize_opt_id"
    )]
    pub user_id: Option<i64>,
    /// 一级分类：system | chat
    #[serde(rename = "type")]
    pub kind: String,
    /// 二级子分类
    pub subtype: String,
    /// 业务负载，必须是 JSON 对象
    pub data: Value,
}

impl PushRequest {
    /// 校验请求并构造服务端下行信封；返回目标用户（`None` 表示广播）。
    pub fn into_envelope(self, max_bytes: usize) -> Result<(Option<i64>, Envelope), AppError> {
        if !self.data.is_object() {
            return Err(AppError::BadRequest(
                "推送内容 data 必须是 JSON 对象".into(),
            ));
        }
        if !is_pushable(&self.kind, &self.subtype) {
            return Err(AppError::BadRequest("不支持手动推送该消息类型".to_string()));
        }

        let user_id = match self.scope {
            PushScope::All => None,
            PushScope::User => Some(
                self.user_id
                    .ok_or_else(|| AppError::BadRequest("指定用户推送必须提供 userId".into()))?,
            ),
        };

        let envelope = Envelope::new(&self.kind, &self.subtype, self.data);
        let size = envelope.to_text()?.len();
        if size > max_bytes {
            return Err(AppError::BadRequest(format!(
                "消息体超过实时通道上限（{size} > {max_bytes} 字节）"
            )));
        }
        Ok((user_id, envelope))
    }
}

/// 允许手动下发的子分类白名单。
fn is_pushable(kind: &str, subtype: &str) -> bool {
    match kind {
        protocol::TYPE_SYSTEM => {
            matches!(subtype, protocol::system::NOTICE | protocol::system::ERROR)
        }
        protocol::TYPE_CHAT => matches!(
            subtype,
            protocol::chat::DELTA | protocol::chat::DONE | protocol::chat::ERROR
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(scope: PushScope, kind: &str, subtype: &str, data: Value) -> PushRequest {
        PushRequest {
            scope,
            user_id: Some(7),
            kind: kind.to_string(),
            subtype: subtype.to_string(),
            data,
        }
    }

    #[test]
    fn accepts_system_notice_for_all() {
        let (user_id, envelope) = request(
            PushScope::All,
            protocol::TYPE_SYSTEM,
            protocol::system::NOTICE,
            json!({ "title": "hi" }),
        )
        .into_envelope(1024)
        .unwrap();
        assert_eq!(user_id, None);
        assert_eq!(envelope.subtype, "system.notice");
    }

    #[test]
    fn user_scope_requires_user_id() {
        let mut req = request(
            PushScope::User,
            protocol::TYPE_CHAT,
            protocol::chat::DELTA,
            json!({ "content": "x" }),
        );
        req.user_id = None;
        assert!(req.into_envelope(1024).is_err());
    }

    #[test]
    fn rejects_connection_lifecycle_and_client_only_subtypes() {
        for (kind, subtype) in [
            (protocol::TYPE_SYSTEM, protocol::system::READY),
            (protocol::TYPE_SYSTEM, protocol::system::PING),
            (protocol::TYPE_CHAT, protocol::chat::MESSAGE),
            (protocol::TYPE_CHAT, protocol::chat::CANCEL),
        ] {
            assert!(
                request(PushScope::All, kind, subtype, json!({}))
                    .into_envelope(1024)
                    .is_err(),
                "{subtype} 不应允许手动推送"
            );
        }
    }

    #[test]
    fn rejects_non_object_and_oversized_payload() {
        assert!(
            request(
                PushScope::All,
                protocol::TYPE_SYSTEM,
                protocol::system::NOTICE,
                json!("text")
            )
            .into_envelope(1024)
            .is_err()
        );
        assert!(
            request(
                PushScope::All,
                protocol::TYPE_SYSTEM,
                protocol::system::NOTICE,
                json!({ "title": "x".repeat(2048) })
            )
            .into_envelope(512)
            .is_err()
        );
    }
}
