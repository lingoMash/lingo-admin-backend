//! 在线用户监控：实时连接聚合、数据范围收窄与强制下线计划。
//!
//! 在线口径为本节点 WebSocket 实时连接；强制下线通过提升 `token_version`
//! 使该用户全部令牌失效，再借助 Hub 向本节点连接下发 `system.kick`。

use std::collections::HashMap;

use chrono::Utc;
use serde_json::json;

use crate::domain::scope::SUPER_ROLE_CODE;
use crate::domain::{RoleRepository, ToolRepository, UserRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::service::ws::ConnectionMeta;
use crate::service::ws::protocol::{Envelope, KickPayload, system};
use crate::utils::{id_json, time};

/// 在线用户查询工具名。
pub const ONLINE_LIST_TOOL: &str = "online.list";
/// 强制下线工具名。
pub const ONLINE_KICK_TOOL: &str = "online.kick";

/// 聚合后的在线用户条目：一个用户一行，连接数表示其全部实时连接。
#[derive(Debug, Clone)]
pub struct OnlineUserView {
    /// 用户 id
    pub user_id: i64,
    /// 登录账号
    pub user_name: String,
    /// 昵称
    pub nickname: Option<String>,
    /// 当前连接数
    pub connection_count: usize,
    /// 最近一次连接的客户端 IP
    pub ip: Option<String>,
    /// 最近一次连接的 User-Agent
    pub user_agent: Option<String>,
    /// 最早连接建立时间（毫秒时间戳），即在线起点
    pub connected_at: i64,
}

/// 在线用户分页结果。
pub struct OnlinePage {
    /// 范围内总数
    pub total: i64,
    /// 当前页
    pub list: Vec<OnlineUserView>,
}

/// 强制下线结果：由 API 层把信封投递给 Hub。
pub struct KickOutcome {
    /// 目标用户 id
    pub user_id: i64,
    /// 目标用户账号
    pub user_name: String,
    /// `system.kick` 下行信封
    pub envelope: Envelope,
}

/// 在线用户领域服务。
pub struct OnlineService<'a> {
    users: &'a dyn UserRepository,
    roles: &'a dyn RoleRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> OnlineService<'a> {
    /// 构造服务；仓储由装配根注入。
    pub fn new(
        users: &'a dyn UserRepository,
        roles: &'a dyn RoleRepository,
        tools: &'a dyn ToolRepository,
    ) -> Self {
        Self {
            users,
            roles,
            tools,
        }
    }

    /// 在线用户列表：按用户聚合连接，再按调用者数据范围收窄。
    pub async fn list(
        &self,
        caller: &CallerContext,
        connections: Vec<ConnectionMeta>,
        keyword: Option<String>,
        page: i64,
        page_size: i64,
    ) -> Result<OnlinePage, AppError> {
        ensure_tool(caller, self.tools, ONLINE_LIST_TOOL).await?;

        let keyword = keyword
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty());

        /// 单个用户的连接聚合中间态。
        struct Aggregate {
            connection_count: usize,
            first_at: i64,
            last_at: i64,
            ip: Option<String>,
            user_agent: Option<String>,
        }

        let mut grouped: HashMap<i64, Aggregate> = HashMap::new();
        for connection in connections {
            let entry = grouped
                .entry(connection.user_id)
                .or_insert_with(|| Aggregate {
                    connection_count: 0,
                    first_at: connection.connected_at,
                    last_at: connection.connected_at,
                    ip: connection.ip.clone(),
                    user_agent: connection.user_agent.clone(),
                });
            entry.connection_count += 1;
            entry.first_at = entry.first_at.min(connection.connected_at);
            if connection.connected_at >= entry.last_at {
                entry.last_at = connection.connected_at;
                entry.ip = connection.ip;
                entry.user_agent = connection.user_agent;
            }
        }

        if grouped.is_empty() {
            return Ok(OnlinePage {
                total: 0,
                list: Vec::new(),
            });
        }

        let ids: Vec<i64> = grouped.keys().copied().collect();
        let labels = self.users.visible_labels(&ids, &caller.scope).await?;

        let mut list: Vec<OnlineUserView> = labels
            .into_iter()
            .filter_map(|label| {
                let aggregate = grouped.remove(&label.id)?;
                Some(OnlineUserView {
                    user_id: label.id,
                    user_name: label.user_name,
                    nickname: label.nickname,
                    connection_count: aggregate.connection_count,
                    ip: aggregate.ip,
                    user_agent: aggregate.user_agent,
                    connected_at: aggregate.first_at,
                })
            })
            .filter(|view| match keyword.as_deref() {
                None => true,
                Some(keyword) => {
                    view.user_name.to_lowercase().contains(keyword)
                        || view
                            .nickname
                            .as_deref()
                            .is_some_and(|nickname| nickname.to_lowercase().contains(keyword))
                        || view.ip.as_deref().is_some_and(|ip| ip.contains(keyword))
                }
            })
            .collect();

        list.sort_by_key(|view| std::cmp::Reverse(view.connected_at));

        let total = list.len() as i64;
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let start = ((page - 1) * page_size) as usize;
        let list = list
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect();

        Ok(OnlinePage { total, list })
    }

    /// 强制下线：校验授权与范围后提升令牌版本，并构造 `system.kick` 信封。
    pub async fn kick(
        &self,
        caller: &CallerContext,
        target_id: i64,
    ) -> Result<KickOutcome, AppError> {
        ensure_tool(caller, self.tools, ONLINE_KICK_TOOL).await?;

        if target_id == caller.user_id {
            return Err(AppError::bad_request(
                "online.cannot_force_self",
                "不能强制自己下线",
            ));
        }

        let target = if caller.is_super {
            self.users.find_by_id(target_id).await?
        } else {
            self.users
                .find_by_id_scoped(target_id, &caller.scope)
                .await?
        }
        .ok_or_else(|| {
            AppError::forbidden("online.target_forbidden", "目标用户不存在或超出数据范围")
        })?;

        if !caller.is_super && self.roles.has_role_code(target_id, SUPER_ROLE_CODE).await? {
            return Err(AppError::forbidden(
                "user.forbidden_super",
                "无权操作超级管理员",
            ));
        }

        self.users
            .bump_token_version(target_id, caller.user_id, &caller.scope)
            .await?
            .ok_or_else(|| {
                AppError::forbidden("online.target_forbidden", "目标用户不存在或超出数据范围")
            })?;

        let operator_name = self
            .users
            .find_by_id(caller.user_id)
            .await?
            .map(|user| user.user_name);
        let envelope = Envelope::system(
            system::KICK,
            json!(KickPayload {
                reason: "kicked_by_admin".to_string(),
                operator_id: id_json::id_text(caller.user_id),
                operator_name,
                kicked_at: time::unix_millis(Utc::now()),
            }),
        );

        Ok(KickOutcome {
            user_id: target.id,
            user_name: target.user_name,
            envelope,
        })
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, test_db};
    use crate::utils::id::Snowflake;

    /// 在线工具未包含在初始化快照中，测试前显式补登，供授权用例使用。
    async fn ensure_online_tools(pool: &sqlx::PgPool, ids: &Snowflake) {
        for name in [ONLINE_LIST_TOOL, ONLINE_KICK_TOOL] {
            sqlx::query(
                "INSERT INTO sys_tool
                    (id, name, description, input_schema, exposure, source, version, status, super_only)
                 VALUES ($1, $2, '在线用户测试工具', '{\"type\":\"object\"}'::jsonb, 'api', 'macro', '0.1.0', 'registered', FALSE)
                 ON CONFLICT (name) DO UPDATE SET status = 'registered'",
            )
            .bind(ids.next_id().unwrap())
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    fn caller_context(user_id: i64, scope: ScopeCondition, is_super: bool) -> CallerContext {
        CallerContext {
            user_id,
            dept_id: None,
            is_super,
            scope,
            dept_subtree: None,
            scope_rank: 1,
        }
    }

    async fn dept_of(pool: &sqlx::PgPool, user_id: i64) -> i64 {
        let (dept_id,): (i64,) = sqlx::query_as("SELECT dept_id FROM sys_user WHERE id = $1")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .unwrap();
        dept_id
    }

    async fn grant_super(pool: &sqlx::PgPool, user_id: i64) {
        sqlx::query(
            "INSERT INTO sys_user_role (user_id, role_id)
             SELECT $1, id FROM sys_role WHERE code = 'super'
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
    }

    fn connection(
        user_id: i64,
        connection_id: &str,
        connected_at: i64,
        ip: &str,
    ) -> ConnectionMeta {
        ConnectionMeta {
            user_id,
            connection_id: connection_id.to_string(),
            connected_at,
            ip: Some(ip.to_string()),
            user_agent: Some("test-agent".to_string()),
        }
    }

    #[tokio::test]
    async fn list_aggregates_connections_and_applies_scope() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        ensure_online_tools(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = OnlineService::new(&store, &store, &store);

        let visible = test_db::user_with_tools(&pool, &ids, &[ONLINE_LIST_TOOL]).await;
        let hidden = test_db::user_with_tools(&pool, &ids, &[]).await;
        let caller = caller_context(
            visible,
            ScopeCondition::SelfOnly { user_id: visible },
            false,
        );

        let page = service
            .list(
                &caller,
                vec![
                    connection(visible, "a", 100, "10.0.0.1"),
                    connection(visible, "b", 200, "10.0.0.2"),
                    connection(hidden, "c", 300, "10.0.0.3"),
                ],
                None,
                1,
                10,
            )
            .await
            .unwrap();

        assert_eq!(page.total, 1, "范围外用户不可见");
        let item = &page.list[0];
        assert_eq!(item.user_id, visible);
        assert_eq!(item.user_name, format!("pg_user_{visible}"));
        assert_eq!(item.connection_count, 2);
        assert_eq!(item.connected_at, 100, "在线起点取最早连接时间");
        assert_eq!(item.ip.as_deref(), Some("10.0.0.2"), "IP 取最近连接");
    }

    #[tokio::test]
    async fn list_filters_by_keyword_and_paginates() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        ensure_online_tools(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = OnlineService::new(&store, &store, &store);

        let first = test_db::user_with_tools(&pool, &ids, &[ONLINE_LIST_TOOL]).await;
        let second = test_db::user_with_tools(&pool, &ids, &[]).await;
        let caller = caller_context(first, ScopeCondition::All, true);

        let page = service
            .list(
                &caller,
                vec![
                    connection(first, "a", 100, "10.0.0.1"),
                    connection(second, "b", 200, "192.168.0.9"),
                ],
                Some("192.168".to_string()),
                1,
                10,
            )
            .await
            .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.list[0].user_id, second);

        let paged = service
            .list(
                &caller,
                vec![
                    connection(first, "a", 100, "10.0.0.1"),
                    connection(second, "b", 200, "10.0.0.2"),
                ],
                None,
                2,
                1,
            )
            .await
            .unwrap();
        assert_eq!(paged.total, 2);
        assert_eq!(paged.list.len(), 1);
        assert_eq!(
            paged.list[0].user_id, first,
            "按连接时间倒序后第二页为较早用户"
        );
    }

    #[tokio::test]
    async fn kick_rejects_self_out_of_scope_and_super_target() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        ensure_online_tools(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = OnlineService::new(&store, &store, &store);

        let caller_id = test_db::user_with_tools(&pool, &ids, &[ONLINE_KICK_TOOL]).await;
        let dept_id = dept_of(&pool, caller_id).await;
        let scope = ScopeCondition::Depts {
            include_descendants: false,
            ids: vec![dept_id],
        };
        let caller = caller_context(caller_id, scope, false);

        assert!(matches!(
            service.kick(&caller, caller_id).await,
            Err(AppError::BadRequest(_))
        ));

        let outside = test_db::user_with_tools(&pool, &ids, &[]).await;
        assert!(matches!(
            service.kick(&caller, outside).await,
            Err(AppError::Forbidden(_))
        ));

        let super_target = test_db::user_with_tools(&pool, &ids, &[]).await;
        sqlx::query("UPDATE sys_user SET dept_id = $2 WHERE id = $1")
            .bind(super_target)
            .bind(dept_id)
            .execute(&pool)
            .await
            .unwrap();
        grant_super(&pool, super_target).await;
        assert!(matches!(
            service.kick(&caller, super_target).await,
            Err(AppError::Forbidden(_))
        ));
    }

    #[tokio::test]
    async fn kick_bumps_token_version_for_in_scope_target() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        ensure_online_tools(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = OnlineService::new(&store, &store, &store);

        let caller_id = test_db::user_with_tools(&pool, &ids, &[ONLINE_KICK_TOOL]).await;
        let dept_id = dept_of(&pool, caller_id).await;
        let target = test_db::user_with_tools(&pool, &ids, &[]).await;
        sqlx::query("UPDATE sys_user SET dept_id = $2 WHERE id = $1")
            .bind(target)
            .bind(dept_id)
            .execute(&pool)
            .await
            .unwrap();

        let before = store
            .auth_state(target)
            .await
            .unwrap()
            .unwrap()
            .token_version;
        let caller = caller_context(
            caller_id,
            ScopeCondition::Depts {
                include_descendants: false,
                ids: vec![dept_id],
            },
            false,
        );

        let outcome = service.kick(&caller, target).await.unwrap();
        assert_eq!(outcome.user_id, target);
        assert_eq!(outcome.user_name, format!("pg_user_{target}"));
        assert_eq!(outcome.envelope.subtype, system::KICK);

        let after = store
            .auth_state(target)
            .await
            .unwrap()
            .unwrap()
            .token_version;
        assert_eq!(after, before + 1, "强制下线必须提升令牌版本");
    }

    #[tokio::test]
    async fn online_tools_require_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        ensure_online_tools(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = OnlineService::new(&store, &store, &store);

        let caller_id = test_db::user_with_tools(&pool, &ids, &[]).await;
        let caller = caller_context(caller_id, ScopeCondition::All, false);
        let target = test_db::user_with_tools(&pool, &ids, &[]).await;

        assert!(matches!(
            service.list(&caller, Vec::new(), None, 1, 10).await,
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            service.kick(&caller, target).await,
            Err(AppError::Forbidden(_))
        ));
    }
}
