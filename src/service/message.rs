//! 消息推送：管理端向在线用户下发系统通知。
//!
//! 与实时通道解耦：通道只负责连接与投递，推送目标的可见性、通知内容校验
//! 与信封构造由本模块负责。通知统一使用 `system.notice` 子分类，由客户端
//! 通知中心消费。

use serde::Deserialize;
use serde_json::json;

use crate::domain::{
    MessageCreateInput, MessagePage, MessageQuery, MessageRepository, MessageUnread,
    ToolRepository, UserPageQuery, UserRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::service::ws::protocol::{self, Envelope};

/// 推送工具名：由角色授权，非超级管理员也可使用。
pub const PUSH_TOOL: &str = "message.push";

/// 通知分组取值：0 通知 / 1 消息 / 2 待办，与通知中心分组一致。
pub const NOTICE_TYPES: [i16; 3] = [0, 1, 2];

/// 通知级别取值：决定通知中心标签颜色。
pub const NOTICE_LEVELS: [&str; 4] = ["info", "success", "warning", "error"];

/// 标题最大字符数。
const TITLE_MAX: usize = 64;
/// 正文最大字符数。
const CONTENT_MAX: usize = 2000;
/// 单次推送的目标用户上限。
const TARGET_MAX: usize = 100;

/// 可选推送用户：只含选择器所需的非敏感字段。
#[derive(Debug, Clone)]
pub struct MessageTarget {
    /// 用户 id
    pub id: i64,
    /// 登录账号
    pub user_name: String,
    /// 昵称
    pub nickname: Option<String>,
}

/// 可选推送用户分页结果。
#[derive(Debug, Clone)]
pub struct MessageTargetPage {
    /// 满足条件的用户总数
    pub total: i64,
    /// 当前页用户
    pub list: Vec<MessageTarget>,
}

/// 推送范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PushScope {
    /// 全部在线连接
    All,
    /// 指定用户（多选）
    Users,
}

/// 推送入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushRequest {
    /// 推送范围
    pub scope: PushScope,
    /// 指定用户时必填；兼容数字与数字字符串
    #[serde(default, deserialize_with = "crate::utils::id_json::deserialize_ids")]
    pub user_ids: Vec<i64>,
    /// 通知标题
    pub title: String,
    /// 通知正文
    pub content: String,
    /// 通知级别：info / success / warning / error，缺省 info
    #[serde(default)]
    pub level: Option<String>,
    /// 通知分组：0 通知 / 1 消息 / 2 待办，缺省 0
    #[serde(rename = "type", default)]
    pub notice_type: Option<i16>,
}

/// 通过校验的推送内容；由 API 层原样交给落库方法，不对外暴露字段。
#[derive(Debug)]
pub(crate) struct PushNotice {
    scope: PushScope,
    user_ids: Vec<i64>,
    title: String,
    content: String,
    level: String,
    notice_type: i16,
}

impl PushRequest {
    /// 校验内容并规范目标用户集合。
    fn validate(self) -> Result<PushNotice, AppError> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(AppError::bad_request(
                "notice.title_required",
                "通知标题不能为空",
            ));
        }
        if title.chars().count() > TITLE_MAX {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("通知标题不能超过 {TITLE_MAX} 个字符"),
            ));
        }

        let content = self.content.trim();
        if content.is_empty() {
            return Err(AppError::bad_request(
                "notice.content_required",
                "通知内容不能为空",
            ));
        }
        if content.chars().count() > CONTENT_MAX {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("通知内容不能超过 {CONTENT_MAX} 个字符"),
            ));
        }

        let level = self.level.unwrap_or_else(|| "info".to_string());
        if !NOTICE_LEVELS.contains(&level.as_str()) {
            return Err(AppError::bad_request(
                "notice.level_invalid",
                "通知级别只能为 info / success / warning / error",
            ));
        }

        let notice_type = self.notice_type.unwrap_or(0);
        if !NOTICE_TYPES.contains(&notice_type) {
            return Err(AppError::bad_request(
                "notice.group_invalid",
                "通知分组只能为 0 / 1 / 2",
            ));
        }

        let mut user_ids = self.user_ids;
        user_ids.sort_unstable();
        user_ids.dedup();
        if self.scope == PushScope::Users {
            if user_ids.is_empty() {
                return Err(AppError::bad_request(
                    "notice.users_required",
                    "指定用户推送必须至少选择一个用户",
                ));
            }
            if user_ids.len() > TARGET_MAX {
                return Err(AppError::bad_request(
                    "common.invalid_param",
                    format!("单次推送最多选择 {TARGET_MAX} 个用户"),
                ));
            }
        } else {
            // 全部在线时忽略前端残留的选择
            user_ids.clear();
        }

        Ok(PushNotice {
            scope: self.scope,
            user_ids,
            title: title.to_string(),
            content: content.to_string(),
            level,
            notice_type,
        })
    }
}

impl PushNotice {
    /// 构造服务端下行信封，并按实时通道单条消息上限校验体积。
    fn to_envelope(&self, max_bytes: usize) -> Result<Envelope, AppError> {
        let envelope = Envelope::system(
            protocol::system::NOTICE,
            json!({
                "type": self.notice_type,
                "title": self.title,
                "content": self.content,
                "level": self.level,
            }),
        );
        let size = envelope.to_text()?.len();
        if size > max_bytes {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("消息体超过实时通道上限（{size} > {max_bytes} 字节）"),
            ));
        }
        Ok(envelope)
    }
}

/// 一次推送的执行计划：目标集合、下行信封与待落库内容。
#[derive(Debug)]
pub struct PushPlan {
    /// 目标用户；None 表示广播全部在线连接
    pub user_ids: Option<Vec<i64>>,
    /// 服务端下行信封
    pub envelope: Envelope,
    /// 通过校验的内容，供按接收人落库
    pub(crate) notice: PushNotice,
}

/// 消息推送领域服务：目标可见性、推送计划与本人消息集中在此。
pub struct MessageService<'a> {
    users: &'a dyn UserRepository,
    tools: &'a dyn ToolRepository,
    messages: &'a dyn MessageRepository,
}

impl<'a> MessageService<'a> {
    /// 构造消息推送服务；仓储由装配根注入。
    pub fn new(
        users: &'a dyn UserRepository,
        tools: &'a dyn ToolRepository,
        messages: &'a dyn MessageRepository,
    ) -> Self {
        Self {
            users,
            tools,
            messages,
        }
    }

    /// 可选推送用户：仅启用账号，按调用者数据范围收窄。
    pub async fn targets(
        &self,
        caller: &CallerContext,
        keyword: Option<String>,
        page: i64,
        page_size: i64,
    ) -> Result<MessageTargetPage, AppError> {
        ensure_tool(caller, self.tools, PUSH_TOOL).await?;

        let query = UserPageQuery {
            page,
            page_size,
            keyword: keyword
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            status: Some(1),
            dept_ids: None,
        };
        let result = self.users.page(&query, &caller.scope).await?;

        Ok(MessageTargetPage {
            total: result.total,
            list: result
                .list
                .into_iter()
                .map(|user| MessageTarget {
                    id: user.id,
                    user_name: user.user_name,
                    nickname: user.nickname,
                })
                .collect(),
        })
    }

    /// 生成推送计划：校验目标在调用者数据范围内，并构造下行信封。
    pub async fn plan_push(
        &self,
        caller: &CallerContext,
        request: PushRequest,
        max_bytes: usize,
    ) -> Result<PushPlan, AppError> {
        ensure_tool(caller, self.tools, PUSH_TOOL).await?;

        let notice = request.validate()?;
        let user_ids = match notice.scope {
            PushScope::All => None,
            PushScope::Users => {
                for user_id in &notice.user_ids {
                    if self
                        .users
                        .find_by_id_scoped(*user_id, &caller.scope)
                        .await?
                        .is_none()
                    {
                        return Err(AppError::forbidden(
                            "notice.target_forbidden",
                            "推送目标不存在或超出数据范围",
                        ));
                    }
                }
                Some(notice.user_ids.clone())
            }
        };

        let envelope = notice.to_envelope(max_bytes)?;
        Ok(PushPlan {
            user_ids,
            envelope,
            notice,
        })
    }

    /// 按接收人批量落库；落库失败由调用方中断投递。
    pub async fn record(
        &self,
        sender_id: i64,
        recipients: &[i64],
        notice: &PushNotice,
    ) -> Result<usize, AppError> {
        let inputs: Vec<MessageCreateInput> = recipients
            .iter()
            .map(|user_id| MessageCreateInput {
                user_id: *user_id,
                sender_id: Some(sender_id),
                category: notice.notice_type,
                level: notice.level.clone(),
                title: notice.title.clone(),
                content: notice.content.clone(),
            })
            .collect();
        Ok(self.messages.create_many(&inputs).await?)
    }

    /// 我的消息分页；接收人固定为当前登录用户。
    pub async fn page_mine(
        &self,
        user_id: i64,
        query: MessageQuery,
    ) -> Result<MessagePage, AppError> {
        Ok(self.messages.page(user_id, &query).await?)
    }

    /// 我的未读数统计。
    pub async fn unread_mine(&self, user_id: i64) -> Result<MessageUnread, AppError> {
        Ok(self.messages.unread(user_id).await?)
    }

    /// 标记单条消息已读；仅命中本人的未读记录。
    pub async fn mark_read(&self, user_id: i64, id: i64) -> Result<(), AppError> {
        if self.messages.mark_read(user_id, id).await? {
            Ok(())
        } else {
            Err(AppError::not_found("message.not_found", "消息不存在或已读"))
        }
    }

    /// 标记我的全部消息已读，返回更新条数。
    pub async fn mark_all_read(&self, user_id: i64) -> Result<u64, AppError> {
        Ok(self.messages.mark_all_read(user_id).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn request(scope: PushScope, user_ids: Vec<i64>) -> PushRequest {
        PushRequest {
            scope,
            user_ids,
            title: "系统维护通知".to_string(),
            content: "今晚 22:00 进行例行维护".to_string(),
            level: None,
            notice_type: None,
        }
    }

    #[test]
    fn builds_system_notice_envelope_for_all_online() {
        let envelope = request(PushScope::All, vec![7])
            .validate()
            .unwrap()
            .to_envelope(1024)
            .unwrap();
        assert_eq!(envelope.kind, protocol::TYPE_SYSTEM);
        assert_eq!(envelope.subtype, protocol::system::NOTICE);
        assert_eq!(envelope.data["title"], "系统维护通知");
        assert_eq!(envelope.data["level"], "info");
        assert_eq!(envelope.data["type"], 0);
    }

    #[test]
    fn users_scope_requires_target_and_normalizes_ids() {
        assert!(request(PushScope::Users, vec![]).validate().is_err());

        let notice = request(PushScope::Users, vec![3, 1, 3]).validate().unwrap();
        assert_eq!(notice.user_ids, vec![1, 3]);

        let all = request(PushScope::All, vec![3, 1]).validate().unwrap();
        assert!(all.user_ids.is_empty(), "全部在线时忽略用户选择");
    }

    #[test]
    fn rejects_blank_or_oversized_text() {
        let mut blank_title = request(PushScope::All, vec![]);
        blank_title.title = "  ".to_string();
        assert!(blank_title.validate().is_err());

        let mut blank_content = request(PushScope::All, vec![]);
        blank_content.content = String::new();
        assert!(blank_content.validate().is_err());

        let mut long_title = request(PushScope::All, vec![]);
        long_title.title = "标".repeat(TITLE_MAX + 1);
        assert!(long_title.validate().is_err());

        let mut long_content = request(PushScope::All, vec![]);
        long_content.content = "内".repeat(CONTENT_MAX + 1);
        assert!(long_content.validate().is_err());
    }

    #[test]
    fn rejects_unknown_level_and_notice_type() {
        let mut bad_level = request(PushScope::All, vec![]);
        bad_level.level = Some("fatal".to_string());
        assert!(bad_level.validate().is_err());

        let mut bad_type = request(PushScope::All, vec![]);
        bad_type.notice_type = Some(3);
        assert!(bad_type.validate().is_err());
    }

    #[test]
    fn rejects_oversized_payload_against_channel_limit() {
        let result = request(PushScope::All, vec![])
            .validate()
            .unwrap()
            .to_envelope(64);
        assert!(result.is_err());
    }

    #[test]
    fn rejects_more_than_target_limit() {
        let ids: Vec<i64> = (1..=TARGET_MAX as i64 + 1).collect();
        assert!(request(PushScope::Users, ids).validate().is_err());
    }

    #[test]
    fn envelope_payload_carries_custom_level_and_group() {
        let mut req = request(PushScope::All, vec![]);
        req.level = Some("warning".to_string());
        req.notice_type = Some(2);
        let envelope = req.validate().unwrap().to_envelope(1024).unwrap();
        let payload: Value = envelope.data.clone();
        assert_eq!(payload["level"], "warning");
        assert_eq!(payload["type"], 2);
    }
}
