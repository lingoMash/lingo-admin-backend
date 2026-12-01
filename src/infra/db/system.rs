use std::sync::Arc;

use sqlx::PgPool;

use crate::domain::{LoginLogEntry, OperLogEntry, ToolRegistryEntry, ToolSpec, plan_reconcile};
use crate::utils::id::Snowflake;

/// 启动对账结果。
#[derive(Debug, Clone, Default)]
pub(crate) struct ReconcileReport {
    /// 代码有库无、本次补登的工具
    pub(crate) inserted: Vec<String>,
    /// 代码与库都有、本次刷新描述的工具
    pub(crate) refreshed: Vec<String>,
    /// 库有代码无、本次停用的工具
    pub(crate) disabled: Vec<String>,
}

/// 系统通道：启动对账与审计落库专用。
///
/// 没有调用者，无法按调用者本位生成范围条件，因此不接收也不生成范围条件。
/// 只由装配根构造并交给启动引导与审计模块；业务接口与工具实现都拿不到本类型。
#[derive(Clone)]
pub(crate) struct SystemChannel {
    pool: PgPool,
    ids: Arc<Snowflake>,
}

impl SystemChannel {
    /// 仅装配根调用；业务模块不得构造系统通道。
    pub(crate) fn new(pool: PgPool, ids: Arc<Snowflake>) -> Self {
        Self { pool, ids }
    }

    /// 写入登录日志；部门与操作人按写入时快照落库。
    pub(crate) async fn write_login_log(&self, entry: &LoginLogEntry) -> anyhow::Result<()> {
        let id = self.ids.next_id()?;
        sqlx::query(
            "INSERT INTO sys_login_log
                (id, user_id, user_name, ip, user_agent, status, message, dept_id, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $2)",
        )
        .bind(id)
        .bind(entry.user_id)
        .bind(&entry.user_name)
        .bind(&entry.ip)
        .bind(&entry.user_agent)
        .bind(entry.status)
        .bind(&entry.message)
        .bind(entry.dept_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// 写入操作日志；部门与操作人按写入时快照落库。
    pub(crate) async fn write_oper_log(&self, entry: &OperLogEntry) -> anyhow::Result<()> {
        let id = self.ids.next_id()?;
        sqlx::query(
            "INSERT INTO sys_oper_log
                (id, user_id, dept_id, module, action, method, path, params, result, cost_ms, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $2)",
        )
        .bind(id)
        .bind(entry.user_id)
        .bind(entry.dept_id)
        .bind(&entry.module)
        .bind(&entry.action)
        .bind(&entry.method)
        .bind(&entry.path)
        .bind(&entry.params)
        .bind(&entry.result)
        .bind(entry.cost_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// 启动对账：按代码注册表补登缺失工具、刷新描述、停用已下线工具。
    ///
    /// 全程经系统通道完成，不受范围条件影响；只动 `sys_tool`，
    /// 不写入 `sys_role_tool`，因此补登的工具初始没有任何授权。
    pub(crate) async fn reconcile_tools(
        &self,
        code: &[ToolSpec],
    ) -> anyhow::Result<ReconcileReport> {
        let mut tx = self.pool.begin().await?;

        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT name, source FROM sys_tool ORDER BY name")
                .fetch_all(&mut *tx)
                .await?;
        let existing: Vec<ToolRegistryEntry> = rows
            .into_iter()
            .map(|(name, source)| ToolRegistryEntry { name, source })
            .collect();
        let plan = plan_reconcile(code, &existing);

        for spec in &plan.inserts {
            let id = self.ids.next_id()?;
            sqlx::query(
                "INSERT INTO sys_tool
                    (id, name, description, input_schema, output_schema, exposure, route,
                     source, version, status, super_only)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'macro', $8, 'registered', $9)
                 ON CONFLICT (name) DO NOTHING",
            )
            .bind(id)
            .bind(&spec.name)
            .bind(&spec.description)
            .bind(&spec.input_schema)
            .bind(&spec.output_schema)
            .bind(&spec.exposure)
            .bind(&spec.route)
            .bind(&spec.version)
            .bind(spec.super_only)
            .execute(&mut *tx)
            .await?;
        }

        for spec in &plan.updates {
            sqlx::query(
                "UPDATE sys_tool SET
                    description = $2, input_schema = $3, output_schema = $4,
                    exposure = $5, route = $6, version = $7, super_only = $8,
                    updated_at = now()
                 WHERE name = $1",
            )
            .bind(&spec.name)
            .bind(&spec.description)
            .bind(&spec.input_schema)
            .bind(&spec.output_schema)
            .bind(&spec.exposure)
            .bind(&spec.route)
            .bind(&spec.version)
            .bind(spec.super_only)
            .execute(&mut *tx)
            .await?;
        }

        if !plan.disable.is_empty() {
            sqlx::query(
                "UPDATE sys_tool SET status = 'disabled', updated_at = now()
                 WHERE source = 'macro' AND name = ANY($1)",
            )
            .bind(&plan.disable)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;

        Ok(ReconcileReport {
            inserted: plan.inserts.iter().map(|spec| spec.name.clone()).collect(),
            refreshed: plan.updates.iter().map(|spec| spec.name.clone()).collect(),
            disabled: plan.disable,
        })
    }

    /// 启动幂等引导：提示词管理页面与按钮。
    ///
    /// 按钮按 `sys_tool.name` 绑定，因此必须在工具对账之后调用；
    /// 只补菜单节点，不写入任何角色授权，授权仍由管理员在角色树中勾选。
    pub(crate) async fn ensure_prompt_menus(&self) -> anyhow::Result<usize> {
        // 页面节点：挂在「系统设置」目录下，排在消息推送之后
        const PAGE: (&str, &str, &str, &str, &str, i32) = (
            "promptSetting",
            "提示词管理",
            "/setting/prompt",
            "/setting/prompt/index.vue",
            "icon-park-outline:robot",
            12,
        );
        // 按钮节点：展示名 + 绑定的工具名
        const BUTTONS: &[(&str, &str, &str)] = &[
            ("promptList", "查询提示词", "prompt.list"),
            ("promptGet", "查询提示词详情", "prompt.get"),
            ("promptCreate", "新增提示词", "prompt.create"),
            ("promptUpdate", "编辑提示词", "prompt.update"),
            ("promptDelete", "删除提示词", "prompt.delete"),
            ("promptDefault", "设为默认", "prompt.default"),
            ("promptStatus", "启停提示词", "prompt.status"),
            ("promptRollback", "回滚版本", "prompt.rollback"),
            ("promptPreview", "预览提示词", "prompt.preview"),
            ("promptEval", "运行评测", "prompt.eval"),
        ];

        let mut tx = self.pool.begin().await?;
        let parent: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM sys_menu WHERE name = 'setting' AND type = 'dir'")
                .fetch_optional(&mut *tx)
                .await?;
        let Some((parent_id,)) = parent else {
            tx.rollback().await?;
            tracing::warn!("菜单树缺少「系统设置」目录，跳过提示词菜单引导");
            return Ok(0);
        };

        let mut inserted = 0;
        let existing: Option<(i64,)> = sqlx::query_as("SELECT id FROM sys_menu WHERE name = $1")
            .bind(PAGE.0)
            .fetch_optional(&mut *tx)
            .await?;
        let page_id = match existing {
            Some((id,)) => id,
            None => {
                let id = self.ids.next_id()?;
                sqlx::query(
                    "INSERT INTO sys_menu
                        (id, pid, type, name, title, path, component_path, icon, sort, meta, status)
                     VALUES ($1, $2, 'menu', $3, $4, $5, $6, $7, $8, '{}'::jsonb, 1)",
                )
                .bind(id)
                .bind(parent_id)
                .bind(PAGE.0)
                .bind(PAGE.1)
                .bind(PAGE.2)
                .bind(PAGE.3)
                .bind(PAGE.4)
                .bind(PAGE.5)
                .execute(&mut *tx)
                .await?;
                inserted += 1;
                id
            }
        };

        for (index, (name, title, tool_name)) in BUTTONS.iter().enumerate() {
            let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM sys_menu WHERE name = $1")
                .bind(*name)
                .fetch_optional(&mut *tx)
                .await?;
            if exists.is_some() {
                continue;
            }
            let tool: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM sys_tool WHERE name = $1 AND status = 'registered'")
                    .bind(*tool_name)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((tool_id,)) = tool else {
                tracing::warn!(tool = *tool_name, "提示词菜单按钮缺少对应工具，跳过");
                continue;
            };
            // 一个工具只绑定一个菜单节点，避免与手工配置冲突
            let bound: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM sys_menu WHERE tool_id = $1")
                    .bind(tool_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if bound.is_some() {
                continue;
            }
            let id = self.ids.next_id()?;
            sqlx::query(
                "INSERT INTO sys_menu
                    (id, pid, type, name, title, sort, tool_id, meta, status)
                 VALUES ($1, $2, 'button', $3, $4, $5, $6, '{}'::jsonb, 1)",
            )
            .bind(id)
            .bind(page_id)
            .bind(*name)
            .bind(*title)
            .bind(i32::try_from(index).unwrap_or(0) + 1)
            .bind(tool_id)
            .execute(&mut *tx)
            .await?;
            inserted += 1;
        }

        tx.commit().await?;
        Ok(inserted)
    }

    /// 启动幂等引导：知识库目录、管理页与按钮。
    ///
    /// 结构与提示词菜单一致：目录 → 页面 → 按钮；按钮按工具名绑定，
    /// 因此必须在工具对账之后调用，且不写入任何角色授权。
    pub(crate) async fn ensure_kb_menus(&self) -> anyhow::Result<usize> {
        const DIR: (&str, &str, &str, &str, i32) = (
            "knowledge",
            "知识库",
            "/knowledge",
            "icon-park-outline:book-one",
            20,
        );
        const PAGE: (&str, &str, &str, &str, i32) = (
            "knowledgeLibrary",
            "知识库管理",
            "/knowledge/library",
            "/knowledge/index.vue",
            1,
        );
        const BUTTONS: &[(&str, &str, &str)] = &[
            ("kbRead", "查看知识库", "kb.read"),
            ("kbAsk", "检索知识库", "kb.ask"),
            ("kbDocCreate", "新建文档", "kb.doc.create"),
            ("kbDocUpdate", "编辑文档", "kb.doc.update"),
            ("kbDocDelete", "删除文档", "kb.doc.delete"),
            ("kbFolderManage", "目录管理", "kb.folder.manage"),
            ("kbSummaryEdit", "编辑目录概要", "kb.summary.edit"),
            ("kbIngest", "上传入库", "kb.ingest"),
            ("kbSpaceManage", "空间管理", "kb.space.manage"),
            ("kbGrantManage", "授权管理", "kb.grant.manage"),
        ];

        let mut tx = self.pool.begin().await?;
        let mut inserted = 0;

        let existing: Option<(i64,)> = sqlx::query_as("SELECT id FROM sys_menu WHERE name = $1")
            .bind(DIR.0)
            .fetch_optional(&mut *tx)
            .await?;
        let dir_id = match existing {
            Some((id,)) => id,
            None => {
                let id = self.ids.next_id()?;
                sqlx::query(
                    "INSERT INTO sys_menu
                        (id, pid, type, name, title, path, icon, sort, meta, status)
                     VALUES ($1, NULL, 'dir', $2, $3, $4, $5, $6, '{}'::jsonb, 1)",
                )
                .bind(id)
                .bind(DIR.0)
                .bind(DIR.1)
                .bind(DIR.2)
                .bind(DIR.3)
                .bind(DIR.4)
                .execute(&mut *tx)
                .await?;
                inserted += 1;
                id
            }
        };

        let existing: Option<(i64,)> = sqlx::query_as("SELECT id FROM sys_menu WHERE name = $1")
            .bind(PAGE.0)
            .fetch_optional(&mut *tx)
            .await?;
        let page_id = match existing {
            Some((id,)) => id,
            None => {
                let id = self.ids.next_id()?;
                sqlx::query(
                    "INSERT INTO sys_menu
                        (id, pid, type, name, title, path, component_path, sort, meta, status)
                     VALUES ($1, $2, 'menu', $3, $4, $5, $6, $7, '{}'::jsonb, 1)",
                )
                .bind(id)
                .bind(dir_id)
                .bind(PAGE.0)
                .bind(PAGE.1)
                .bind(PAGE.2)
                .bind(PAGE.3)
                .bind(PAGE.4)
                .execute(&mut *tx)
                .await?;
                inserted += 1;
                id
            }
        };

        for (index, (name, title, tool_name)) in BUTTONS.iter().enumerate() {
            let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM sys_menu WHERE name = $1")
                .bind(*name)
                .fetch_optional(&mut *tx)
                .await?;
            if exists.is_some() {
                continue;
            }
            let tool: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM sys_tool WHERE name = $1 AND status = 'registered'")
                    .bind(*tool_name)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((tool_id,)) = tool else {
                tracing::warn!(tool = *tool_name, "知识库菜单按钮缺少对应工具，跳过");
                continue;
            };
            let bound: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM sys_menu WHERE tool_id = $1")
                    .bind(tool_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if bound.is_some() {
                continue;
            }
            let id = self.ids.next_id()?;
            sqlx::query(
                "INSERT INTO sys_menu
                    (id, pid, type, name, title, sort, tool_id, meta, status)
                 VALUES ($1, $2, 'button', $3, $4, $5, $6, '{}'::jsonb, 1)",
            )
            .bind(id)
            .bind(page_id)
            .bind(*name)
            .bind(*title)
            .bind(i32::try_from(index).unwrap_or(0) + 1)
            .bind(tool_id)
            .execute(&mut *tx)
            .await?;
            inserted += 1;
        }

        tx.commit().await?;
        Ok(inserted)
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;
    use crate::service::tool_catalog;
    use serde_json::json;

    fn spec(name: &str, description: &str, super_only: bool) -> ToolSpec {
        ToolSpec {
            name: name.to_string(),
            description: description.to_string(),
            input_schema: json!({"type": "object"}),
            output_schema: None,
            exposure: "api".to_string(),
            route: None,
            version: "0.1.0".to_string(),
            super_only,
        }
    }

    async fn insert_tool(
        pool: &PgPool,
        id: i64,
        name: &str,
        description: &str,
        source: &str,
        status: &str,
        super_only: bool,
    ) {
        sqlx::query(
            "INSERT INTO sys_tool
                (id, name, description, input_schema, source, version, status, super_only)
             VALUES ($1, $2, $3, '{\"type\":\"object\"}'::jsonb, $4, '0.1.0', $5, $6)",
        )
        .bind(id)
        .bind(name)
        .bind(description)
        .bind(source)
        .bind(status)
        .bind(super_only)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn reconcile_inserts_refreshes_disables_and_never_grants() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        let suffix = ids.next_id().unwrap().to_string();

        let new_tool = format!("pg.new_{suffix}");
        let super_tool = format!("pg.super_{suffix}");
        let refresh_tool = format!("pg.refresh_{suffix}");
        let legacy_tool = format!("pg.legacy_{suffix}");
        let manual_tool = format!("pg.manual_{suffix}");

        insert_tool(
            &pool,
            ids.next_id().unwrap(),
            &refresh_tool,
            "旧描述",
            "macro",
            "disabled",
            false,
        )
        .await;
        insert_tool(
            &pool,
            ids.next_id().unwrap(),
            &legacy_tool,
            "已下线",
            "macro",
            "registered",
            false,
        )
        .await;
        insert_tool(
            &pool,
            ids.next_id().unwrap(),
            &manual_tool,
            "外部工具",
            "manual",
            "registered",
            true,
        )
        .await;

        let mut code = tool_catalog::catalog();
        code.push(spec(&new_tool, "补登工具", false));
        code.push(spec(&super_tool, "超管专用", true));
        code.push(spec(&refresh_tool, "新描述", false));

        let report = channel.reconcile_tools(&code).await.unwrap();
        assert!(report.inserted.contains(&new_tool));
        assert!(report.inserted.contains(&super_tool));
        assert!(report.refreshed.contains(&refresh_tool));
        assert!(report.disabled.contains(&legacy_tool));
        assert!(
            !report.disabled.contains(&manual_tool),
            "手工注册的外部工具不由代码注册表停用"
        );

        // 补登：已注册、super_only 原样落库、零授权
        let (status, super_only): (String, bool) =
            sqlx::query_as("SELECT status, super_only FROM sys_tool WHERE name = $1")
                .bind(&super_tool)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "registered");
        assert!(super_only);
        let (grants,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sys_role_tool rt
             JOIN sys_tool t ON t.id = rt.tool_id WHERE t.name = $1",
        )
        .bind(&new_tool)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(grants, 0, "补登不得产生任何授权");

        // 刷新描述但保留管理员停用状态
        let (description, status): (String, String) =
            sqlx::query_as("SELECT description, status FROM sys_tool WHERE name = $1")
                .bind(&refresh_tool)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(description, "新描述");
        assert_eq!(status, "disabled");

        // 已下线停用、手工工具保留
        let (status,): (String,) = sqlx::query_as("SELECT status FROM sys_tool WHERE name = $1")
            .bind(&legacy_tool)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "disabled");
        let (status,): (String,) = sqlx::query_as("SELECT status FROM sys_tool WHERE name = $1")
            .bind(&manual_tool)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "registered");
    }
}
