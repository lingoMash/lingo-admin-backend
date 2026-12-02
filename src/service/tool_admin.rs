use serde_json::{Value, json};

use crate::domain::{
    MenuRepository, Tool, ToolModulePage, ToolPageQuery, ToolQuery, ToolRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::utils::id_json;

/// 工具清单与详情所需工具。
pub const TOOL_LIST: &str = "tool.list";
/// 启停工具所需工具。
pub const TOOL_STATUS: &str = "tool.status";
/// 删除工具所需工具。
pub const TOOL_DELETE: &str = "tool.delete";
/// 在线调用测试所需工具。
pub const TOOL_TEST: &str = "tool.test";

/// 暴露面取值
pub const TOOL_EXPOSURES: [&str; 3] = ["llm", "api", "both"];
/// 启停状态取值
pub const TOOL_STATUSES: [&str; 2] = ["registered", "disabled"];

/// 工具管理服务：清单、详情、启停、删除。写操作由工具授权判定。
pub struct ToolAdminService<'a> {
    tools: &'a dyn ToolRepository,
    menus: &'a dyn MenuRepository,
}

impl<'a> ToolAdminService<'a> {
    /// 绑定工具与菜单仓储。
    pub fn new(tools: &'a dyn ToolRepository, menus: &'a dyn MenuRepository) -> Self {
        Self { tools, menus }
    }

    /// 工具清单：按功能模块分组分页，管理视图可看到已停用工具。
    pub async fn list(
        &self,
        caller: &CallerContext,
        query: &ToolPageQuery,
    ) -> Result<ToolModulePage, AppError> {
        ensure_tool(caller, self.tools, TOOL_LIST).await?;
        validate_query(&query.filter)?;
        Ok(self.tools.page_grouped(query).await?)
    }

    /// 按钮绑定候选：全部已注册工具，供菜单表单选择。
    pub async fn options(&self, caller: &CallerContext) -> Result<Vec<Tool>, AppError> {
        ensure_tool(caller, self.tools, TOOL_LIST).await?;
        Ok(self.tools.list_registered().await?)
    }

    /// 工具详情：含 input / output schema 与来源、版本。
    pub async fn detail(&self, caller: &CallerContext, id: i64) -> Result<Tool, AppError> {
        ensure_tool(caller, self.tools, TOOL_LIST).await?;
        self.tools
            .find_tool(id)
            .await?
            .ok_or_else(|| AppError::not_found("tool.not_found", "工具不存在"))
    }

    /// 启停工具；只接受 registered / disabled。
    pub async fn update_status(
        &self,
        caller: &CallerContext,
        id: i64,
        status: &str,
    ) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, TOOL_STATUS).await?;
        if !TOOL_STATUSES.contains(&status) {
            return Err(AppError::bad_request(
                "tool.status_invalid",
                "工具状态只能为 registered / disabled",
            ));
        }
        if !self.tools.update_status(id, status).await? {
            return Err(AppError::not_found("tool.not_found", "工具不存在"));
        }
        Ok(())
    }

    /// 删除工具：必须先停用，且没有任何菜单按钮引用。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, TOOL_DELETE).await?;
        let tool = self
            .tools
            .find_tool(id)
            .await?
            .ok_or_else(|| AppError::not_found("tool.not_found", "工具不存在"))?;
        if tool.status != "disabled" {
            return Err(AppError::bad_request(
                "tool.delete_requires_disabled",
                "请先停用工具再删除",
            ));
        }
        if self.menus.count_by_tool(id).await? > 0 {
            return Err(AppError::bad_request(
                "tool.menu_reference",
                "工具仍被菜单按钮引用，请先解除绑定",
            ));
        }
        if !self.tools.delete(id).await? {
            return Err(AppError::not_found("tool.not_found", "工具不存在"));
        }
        Ok(())
    }

    /// 在线调用测试的授权判定；实际调用复用统一网关。
    pub async fn ensure_testable(&self, caller: &CallerContext) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, TOOL_TEST).await
    }
}

/// 工具视图：接口与工具调用共用同一份字段映射。
pub fn tool_json(tool: &Tool) -> Value {
    json!({
        "id": id_json::id_text(tool.id),
        "name": tool.name,
        "module": tool.module,
        "description": tool.description,
        "inputSchema": tool.input_schema,
        "outputSchema": tool.output_schema,
        "exposure": tool.exposure,
        "route": tool.route,
        "source": tool.source,
        "version": tool.version,
        "status": tool.status,
        "superOnly": tool.super_only,
    })
}

/// 模块分组分页视图：`total` 为模块数，`list` 的每一项是一个功能模块。
pub fn tool_page_json(page: &ToolModulePage) -> Value {
    let groups: Vec<Value> = page
        .groups
        .iter()
        .map(|group| {
            json!({
                "module": group.module,
                "tools": group.tools.iter().map(tool_json).collect::<Vec<Value>>(),
            })
        })
        .collect();
    json!({ "total": page.total, "list": groups })
}

fn validate_query(query: &ToolQuery) -> Result<(), AppError> {
    if let Some(exposure) = query.exposure.as_deref()
        && !TOOL_EXPOSURES.contains(&exposure)
    {
        return Err(AppError::bad_request(
            "tool.exposure_invalid",
            "暴露面只能为 llm / api / both",
        ));
    }
    if let Some(status) = query.status.as_deref()
        && !TOOL_STATUSES.contains(&status)
    {
        return Err(AppError::bad_request(
            "tool.status_invalid",
            "工具状态只能为 registered / disabled",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, SystemChannel, test_db};
    use crate::service::tool_catalog;

    #[tokio::test]
    async fn list_filters_status_and_delete_requires_disabled_and_unreferenced() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        channel
            .reconcile_tools(&tool_catalog::catalog())
            .await
            .unwrap();
        let service = ToolAdminService::new(&store, &store);

        let caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };

        let suffix = ids.next_id().unwrap().to_string();
        let registered = format!("pgx.admin_reg_{suffix}");
        let disabled = format!("pgy.admin_dis_{suffix}");
        for (name, status) in [(&registered, "registered"), (&disabled, "disabled")] {
            sqlx::query(
                "INSERT INTO sys_tool
                    (id, name, description, input_schema, source, version, status, super_only)
                 VALUES ($1, $2, '管理面测试工具', '{\"type\":\"object\"}'::jsonb, 'manual', '0.1.0', $3, FALSE)",
            )
            .bind(ids.next_id().unwrap())
            .bind(name)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        }

        let keyword = Some(suffix.clone());
        let page_query = |status: Option<&str>| ToolPageQuery {
            filter: ToolQuery {
                keyword: keyword.clone(),
                status: status.map(str::to_string),
                ..Default::default()
            },
            page: 1,
            page_size: 10,
        };
        let all = service.list(&caller, &page_query(None)).await.unwrap();
        assert_eq!(all.total, 2, "两个工具分属不同功能模块");
        assert_eq!(all.groups.len(), 2);
        assert_eq!(all.groups[0].module, "pgx");
        assert_eq!(all.groups[1].module, "pgy");
        assert_eq!(
            all.groups[0].tools.len() + all.groups[1].tools.len(),
            2,
            "管理视图默认不限状态"
        );

        // 分页以模块为单位：每页 1 个模块
        let first_page = service
            .list(
                &caller,
                &ToolPageQuery {
                    page: 1,
                    page_size: 1,
                    ..page_query(None)
                },
            )
            .await
            .unwrap();
        assert_eq!(first_page.total, 2);
        assert_eq!(first_page.groups.len(), 1);
        assert_eq!(first_page.groups[0].module, "pgx");

        let second_page = service
            .list(
                &caller,
                &ToolPageQuery {
                    page: 2,
                    page_size: 1,
                    ..page_query(None)
                },
            )
            .await
            .unwrap();
        assert_eq!(second_page.groups.len(), 1);
        assert_eq!(second_page.groups[0].module, "pgy");

        let only_disabled = service
            .list(&caller, &page_query(Some("disabled")))
            .await
            .unwrap();
        assert_eq!(only_disabled.groups[0].tools.len(), 1);
        assert_eq!(only_disabled.groups[0].tools[0].name, disabled);

        let bad_status = service
            .update_status(&caller, only_disabled.groups[0].tools[0].id, "paused")
            .await;
        assert!(matches!(bad_status, Err(AppError::BadRequest(_))));

        let registered_id = all
            .groups
            .iter()
            .flat_map(|group| group.tools.iter())
            .find(|tool| tool.name == registered)
            .map(|tool| tool.id)
            .unwrap();
        let delete_running = service.delete(&caller, registered_id).await;
        assert!(matches!(delete_running, Err(AppError::BadRequest(_))));

        service
            .update_status(&caller, registered_id, "disabled")
            .await
            .unwrap();

        // 被菜单按钮引用的工具不可删除
        let menu_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_menu (id, pid, type, name, title, tool_id)
             VALUES ($1, NULL, 'button', $2, '测试按钮', $3)",
        )
        .bind(menu_id)
        .bind(format!("pg_menu_{menu_id}"))
        .bind(registered_id)
        .execute(&pool)
        .await
        .unwrap();
        let referenced = service.delete(&caller, registered_id).await;
        assert!(matches!(referenced, Err(AppError::BadRequest(_))));

        sqlx::query("DELETE FROM sys_menu WHERE id = $1")
            .bind(menu_id)
            .execute(&pool)
            .await
            .unwrap();
        service.delete(&caller, registered_id).await.unwrap();
        assert!(store.find_tool(registered_id).await.unwrap().is_none());

        // 无授权的非 super 不得进入管理面
        let denied_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: 0 },
            dept_subtree: Some(Vec::new()),
            scope_rank: 1,
        };
        let denied = service
            .list(
                &denied_caller,
                &ToolPageQuery {
                    filter: ToolQuery::default(),
                    page: 1,
                    page_size: 10,
                },
            )
            .await;
        assert!(matches!(denied, Err(AppError::Forbidden(_))));
    }
}
