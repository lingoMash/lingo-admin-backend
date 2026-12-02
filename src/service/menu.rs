use serde_json::{Value, json};

use crate::domain::{Menu, MenuInput, MenuRepository, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};

/// 菜单写操作的业务草稿：由接口层反序列化后传入，服务层负责校验与落库。
#[derive(Debug, Clone)]
pub struct MenuDraft {
    /// 父节点 id，None 表示根节点
    pub pid: Option<i64>,
    /// 节点类型：dir / menu / button
    pub kind: String,
    /// 菜单名称，全局唯一
    pub name: String,
    /// 展示标题
    pub title: String,
    /// 路由路径，menu 节点必填
    pub path: Option<String>,
    /// 组件路径，menu 节点必填
    pub component_path: Option<String>,
    /// 图标标识，可为空
    pub icon: Option<String>,
    /// 排序值，不能为负
    pub sort: i32,
    /// 绑定工具 id，button 节点必填
    pub tool_id: Option<i64>,
    /// 附加元数据，须为对象
    pub meta: Option<Value>,
    /// 状态：1 启用，0 停用
    pub status: i16,
}

/// 菜单领域服务：集中承载节点字段约束、父子关系与工具绑定规则。
pub struct MenuService<'a> {
    menus: &'a dyn MenuRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> MenuService<'a> {
    /// 绑定菜单与工具仓储。
    pub fn new(menus: &'a dyn MenuRepository, tools: &'a dyn ToolRepository) -> Self {
        Self { menus, tools }
    }

    /// 菜单节点平铺清单，需菜单读取工具授权。
    pub async fn list(&self, caller: &CallerContext) -> Result<Vec<Menu>, AppError> {
        ensure_tool(caller, self.tools, "menu.list").await?;
        Ok(self.menus.list_menus().await?)
    }

    /// 按 id 查询菜单节点。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<Menu, AppError> {
        ensure_tool(caller, self.tools, "menu.get").await?;
        self.menus
            .find_menu(id)
            .await?
            .ok_or_else(|| AppError::not_found("menu.not_found", "菜单节点不存在"))
    }

    /// 新增菜单节点，校验父子关系与工具绑定。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &MenuDraft,
    ) -> Result<Menu, AppError> {
        ensure_tool(caller, self.tools, "menu.create").await?;
        let input = self.build_input(draft, None).await?;
        Ok(self.menus.create_menu(&input).await?)
    }

    /// 编辑菜单节点，存在子节点时不可改节点类型。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &MenuDraft,
    ) -> Result<Menu, AppError> {
        ensure_tool(caller, self.tools, "menu.update").await?;
        let existing = self
            .menus
            .find_menu(id)
            .await?
            .ok_or_else(|| AppError::not_found("menu.not_found", "菜单节点不存在"))?;

        validate_menu_shape(draft)?;
        let next_kind = draft.kind.trim();
        if existing.kind != next_kind && self.menus.count_menu_children(id).await? > 0 {
            return Err(AppError::bad_request(
                "menu.node_type_change_children",
                "该节点存在子节点，不能修改节点类型",
            ));
        }

        let input = self.build_input(draft, Some(id)).await?;
        self.menus
            .update_menu(id, &input)
            .await?
            .ok_or_else(|| AppError::not_found("menu.not_found", "菜单节点不存在"))
    }

    /// 删除菜单节点，存在子节点时拒绝。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "menu.delete").await?;
        if self.menus.find_menu(id).await?.is_none() {
            return Err(AppError::not_found("menu.not_found", "菜单节点不存在"));
        }
        if self.menus.count_menu_children(id).await? > 0 {
            return Err(AppError::bad_request(
                "menu.has_children",
                "该节点存在子节点，请先删除子节点",
            ));
        }
        if !self.menus.delete_menu(id).await? {
            return Err(AppError::not_found("menu.not_found", "菜单节点不存在"));
        }
        Ok(())
    }

    async fn build_input(
        &self,
        draft: &MenuDraft,
        exclude_id: Option<i64>,
    ) -> Result<MenuInput, AppError> {
        validate_menu_shape(draft)?;

        let kind = draft.kind.trim().to_string();
        let name = draft.name.trim().to_string();
        let title = draft.title.trim().to_string();

        if self.menus.menu_name_exists(&name, exclude_id).await? {
            return Err(AppError::bad_request("menu.name_exists", "菜单名称已存在"));
        }

        if let Some(pid) = draft.pid {
            if exclude_id == Some(pid) {
                return Err(AppError::bad_request(
                    "menu.parent_self",
                    "父级节点不能是自身",
                ));
            }
            let parent = self
                .menus
                .find_menu(pid)
                .await?
                .ok_or_else(|| AppError::not_found("menu.parent_missing", "父级节点不存在"))?;
            match kind.as_str() {
                "button" => {
                    if parent.kind != "menu" {
                        return Err(AppError::bad_request(
                            "menu.button_parent_invalid",
                            "按钮只能挂在菜单节点下",
                        ));
                    }
                }
                _ => {
                    if parent.kind != "dir" {
                        return Err(AppError::bad_request(
                            "menu.node_parent_invalid",
                            "目录/页面只能挂在目录节点下",
                        ));
                    }
                }
            }
        } else if kind == "button" {
            return Err(AppError::bad_request(
                "menu.button_parent_invalid",
                "按钮必须挂在菜单节点下",
            ));
        }

        if kind == "button" {
            let tool_id = draft.tool_id.ok_or_else(|| {
                AppError::bad_request("menu.button_requires_tool", "按钮必须绑定工具")
            })?;
            let tool =
                self.tools.find_tool(tool_id).await?.ok_or_else(|| {
                    AppError::bad_request("tool.bound_not_found", "绑定的工具不存在")
                })?;
            if tool.status != "registered" {
                return Err(AppError::bad_request(
                    "tool.bound_disabled",
                    "绑定的工具已停用",
                ));
            }
            if let Some(bound) = self.menus.find_by_tool(tool_id).await?
                && Some(bound.id) != exclude_id
            {
                return Err(AppError::bad_request(
                    "common.invalid_param",
                    format!("工具已绑定到菜单「{}」，一个工具只能关联一次", bound.title),
                ));
            }
        }

        Ok(MenuInput {
            pid: draft.pid,
            kind,
            name,
            title,
            path: normalize_optional(draft.path.as_deref()),
            component_path: normalize_optional(draft.component_path.as_deref()),
            icon: normalize_optional(draft.icon.as_deref()),
            sort: draft.sort,
            tool_id: draft.tool_id,
            meta: draft.meta.clone().unwrap_or_else(|| json!({})),
            status: draft.status,
        })
    }
}

/// 节点字段约束：三类节点的必填项与互斥项。
fn validate_menu_shape(draft: &MenuDraft) -> Result<(), AppError> {
    let kind = draft.kind.trim();
    if !matches!(kind, "dir" | "menu" | "button") {
        return Err(AppError::bad_request(
            "menu.type_invalid",
            "节点类型只能为 dir / menu / button",
        ));
    }
    if draft.name.trim().is_empty() {
        return Err(AppError::bad_request(
            "menu.name_required",
            "菜单名称不能为空",
        ));
    }
    if draft.title.trim().is_empty() {
        return Err(AppError::bad_request(
            "menu.title_required",
            "菜单标题不能为空",
        ));
    }
    if draft.status != 0 && draft.status != 1 {
        return Err(AppError::bad_request(
            "user.status_invalid",
            "状态只能为 0 或 1",
        ));
    }
    if draft.sort < 0 {
        return Err(AppError::bad_request(
            "common.invalid_sort",
            "排序值不能为负数",
        ));
    }
    if let Some(meta) = &draft.meta
        && !meta.is_object()
    {
        return Err(AppError::bad_request(
            "menu.meta_invalid",
            "meta 必须为对象",
        ));
    }

    let has_path = has_text(draft.path.as_deref());
    let has_component = has_text(draft.component_path.as_deref());

    match kind {
        "dir" => {
            if has_component {
                return Err(AppError::bad_request(
                    "menu.dir_no_component",
                    "目录不能配置组件路径",
                ));
            }
            if draft.tool_id.is_some() {
                return Err(AppError::bad_request(
                    "menu.dir_no_tool",
                    "目录不能绑定工具",
                ));
            }
        }
        "menu" => {
            if !has_path || !has_component {
                return Err(AppError::bad_request(
                    "menu.menu_requires_path",
                    "菜单必须配置路由路径与组件路径",
                ));
            }
            if draft.tool_id.is_some() {
                return Err(AppError::bad_request(
                    "menu.menu_no_tool",
                    "菜单不能绑定工具",
                ));
            }
        }
        "button" => {
            if has_path || has_component {
                return Err(AppError::bad_request(
                    "menu.button_no_path",
                    "按钮不能配置路由或组件路径",
                ));
            }
            if draft.tool_id.is_none() {
                return Err(AppError::bad_request(
                    "menu.button_requires_tool",
                    "按钮必须绑定工具",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

fn has_text(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.trim().is_empty())
}

fn normalize_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: &str) -> MenuDraft {
        MenuDraft {
            pid: None,
            kind: kind.to_string(),
            name: "sample".into(),
            title: "示例".into(),
            path: Some("/sample".into()),
            component_path: Some("/demo/sample/index.vue".into()),
            icon: None,
            sort: 1,
            tool_id: Some(1),
            meta: None,
            status: 1,
        }
    }

    #[test]
    fn directory_rejects_component_and_tool() {
        let mut draft = sample("dir");
        assert!(validate_menu_shape(&draft).is_err());

        draft.component_path = None;
        draft.tool_id = None;
        assert!(validate_menu_shape(&draft).is_ok());
    }

    #[test]
    fn menu_requires_path_and_component() {
        let mut draft = sample("menu");
        draft.tool_id = None;
        assert!(validate_menu_shape(&draft).is_ok());

        draft.component_path = None;
        assert!(validate_menu_shape(&draft).is_err());
        draft.component_path = Some("/a.vue".into());
        draft.path = None;
        assert!(validate_menu_shape(&draft).is_err());
    }

    #[test]
    fn button_requires_tool_and_no_route() {
        let mut draft = sample("button");
        draft.path = None;
        draft.component_path = None;
        assert!(validate_menu_shape(&draft).is_ok());

        draft.tool_id = None;
        assert!(validate_menu_shape(&draft).is_err());
        draft.tool_id = Some(1);
        draft.path = Some("/btn".into());
        assert!(validate_menu_shape(&draft).is_err());
    }

    #[test]
    fn unknown_kind_and_bad_status_are_rejected() {
        let mut draft = sample("menu");
        draft.kind = "link".into();
        assert!(validate_menu_shape(&draft).is_err());

        draft.kind = "menu".into();
        draft.status = 2;
        assert!(validate_menu_shape(&draft).is_err());
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::{ScopeCondition, ToolRepository};
    use crate::infra::db::{PgStore, test_db};

    fn caller(user_id: i64) -> CallerContext {
        CallerContext {
            user_id,
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::Empty,
            dept_subtree: Some(Vec::new()),
            scope_rank: 0,
        }
    }

    fn dir_draft(id: i64) -> MenuDraft {
        MenuDraft {
            pid: None,
            kind: "dir".into(),
            name: format!("pg_menu_{id}"),
            title: "授权测试目录".into(),
            path: Some(format!("/pg/{id}")),
            component_path: None,
            icon: None,
            sort: 0,
            tool_id: None,
            meta: None,
            status: 1,
        }
    }

    #[tokio::test]
    async fn menu_writes_require_tool_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = MenuService::new(&store, &store);

        // 无任何授权：默认拒绝
        let outsider = caller(ids.next_id().unwrap());
        let draft = dir_draft(ids.next_id().unwrap());
        assert!(matches!(
            service.create(&outsider, &draft).await,
            Err(AppError::Forbidden(_))
        ));

        // 授予 menu.create：可新增但不可删除
        let creator_id = test_db::user_with_tools(&pool, &ids, &["menu.create"]).await;
        let creator = caller(creator_id);
        let created = service.create(&creator, &draft).await.unwrap();
        assert!(matches!(
            service.delete(&creator, created.id).await,
            Err(AppError::Forbidden(_))
        ));

        // 授予 menu.delete：可删除
        let deleter_id = test_db::user_with_tools(&pool, &ids, &["menu.delete"]).await;
        let deleter = caller(deleter_id);
        service.delete(&deleter, created.id).await.unwrap();

        // profile 工具清单与授权判定同源：各自只看到被授予的工具
        let creator_tools: Vec<String> = store
            .list_for_user(creator_id)
            .await
            .unwrap()
            .into_iter()
            .map(|tool| tool.name)
            .collect();
        assert_eq!(creator_tools, ["menu.create"]);
        let deleter_tools: Vec<String> = store
            .list_for_user(deleter_id)
            .await
            .unwrap()
            .into_iter()
            .map(|tool| tool.name)
            .collect();
        assert_eq!(deleter_tools, ["menu.delete"]);

        // super 跳过授权判定
        let super_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let super_draft = dir_draft(ids.next_id().unwrap());
        service.create(&super_caller, &super_draft).await.unwrap();
    }

    #[tokio::test]
    async fn menu_list_requires_tool_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = MenuService::new(&store, &store);

        let outsider = caller(ids.next_id().unwrap());
        assert!(matches!(
            service.list(&outsider).await,
            Err(AppError::Forbidden(_))
        ));

        let reader = caller(test_db::user_with_tools(&pool, &ids, &["menu.list"]).await);
        assert!(service.list(&reader).await.is_ok());
    }

    #[tokio::test]
    async fn button_binding_is_exclusive_per_tool() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = MenuService::new(&store, &store);
        let super_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };

        let suffix = ids.next_id().unwrap().to_string();
        let mut tool_ids = Vec::new();
        for name in [format!("pgbind.a_{suffix}"), format!("pgbind.b_{suffix}")] {
            let tool_id = ids.next_id().unwrap();
            sqlx::query(
                "INSERT INTO sys_tool
                    (id, name, description, input_schema, source, version, status, super_only)
                 VALUES ($1, $2, '绑定测试工具', '{\"type\":\"object\"}'::jsonb, 'manual', '0.1.0', 'registered', FALSE)",
            )
            .bind(tool_id)
            .bind(&name)
            .execute(&pool)
            .await
            .unwrap();
            tool_ids.push(tool_id);
        }

        let dir = service
            .create(&super_caller, &dir_draft(ids.next_id().unwrap()))
            .await
            .unwrap();
        let page_id = ids.next_id().unwrap();
        let page = service
            .create(
                &super_caller,
                &MenuDraft {
                    pid: Some(dir.id),
                    kind: "menu".into(),
                    name: format!("pg_page_{page_id}"),
                    title: "工具绑定测试页".into(),
                    path: Some(format!("/pg/{page_id}")),
                    component_path: Some("/pg/index.vue".into()),
                    icon: None,
                    sort: 0,
                    tool_id: None,
                    meta: None,
                    status: 1,
                },
            )
            .await
            .unwrap();

        let button = |name: &str, tool_id: i64| MenuDraft {
            pid: Some(page.id),
            kind: "button".into(),
            name: name.to_string(),
            title: "绑定测试按钮".into(),
            path: None,
            component_path: None,
            icon: None,
            sort: 0,
            tool_id: Some(tool_id),
            meta: None,
            status: 1,
        };

        let first = service
            .create(
                &super_caller,
                &button(&format!("pgBtnA_{suffix}"), tool_ids[0]),
            )
            .await
            .unwrap();

        // 同一工具再绑一个按钮：拒绝
        let conflict = service
            .create(
                &super_caller,
                &button(&format!("pgBtnB_{suffix}"), tool_ids[0]),
            )
            .await;
        assert!(matches!(conflict, Err(AppError::BadRequest(_))));

        // 未绑定的工具：允许
        service
            .create(
                &super_caller,
                &button(&format!("pgBtnC_{suffix}"), tool_ids[1]),
            )
            .await
            .unwrap();

        // 编辑自身并保持原工具：允许
        service
            .update(
                &super_caller,
                first.id,
                &button(&format!("pgBtnA_{suffix}"), tool_ids[0]),
            )
            .await
            .unwrap();

        let menu_ids = vec![dir.id, page.id];
        sqlx::query("DELETE FROM sys_menu WHERE id = ANY($1) OR pid = ANY($1)")
            .bind(&menu_ids)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM sys_tool WHERE id = ANY($1)")
            .bind(&tool_ids)
            .execute(&pool)
            .await
            .unwrap();
    }
}
