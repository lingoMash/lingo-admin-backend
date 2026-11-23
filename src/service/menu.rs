use serde_json::{Value, json};

use crate::domain::{Menu, MenuInput, MenuRepository, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};

/// 菜单写操作的业务草稿：由接口层反序列化后传入，服务层负责校验与落库。
#[derive(Debug, Clone)]
pub struct MenuDraft {
    pub pid: Option<i64>,
    pub kind: String,
    pub name: String,
    pub title: String,
    pub path: Option<String>,
    pub component_path: Option<String>,
    pub icon: Option<String>,
    pub sort: i32,
    pub tool_id: Option<i64>,
    pub meta: Option<Value>,
    pub status: i16,
}

/// 菜单领域服务：集中承载节点字段约束、父子关系与工具绑定规则。
pub struct MenuService<'a> {
    menus: &'a dyn MenuRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> MenuService<'a> {
    pub fn new(menus: &'a dyn MenuRepository, tools: &'a dyn ToolRepository) -> Self {
        Self { menus, tools }
    }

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
            .ok_or_else(|| AppError::NotFound("菜单节点不存在".into()))
    }

    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &MenuDraft,
    ) -> Result<Menu, AppError> {
        ensure_tool(caller, self.tools, "menu.create").await?;
        let input = self.build_input(draft, None).await?;
        Ok(self.menus.create_menu(&input).await?)
    }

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
            .ok_or_else(|| AppError::NotFound("菜单节点不存在".into()))?;

        validate_menu_shape(draft)?;
        let next_kind = draft.kind.trim();
        if existing.kind != next_kind && self.menus.count_menu_children(id).await? > 0 {
            return Err(AppError::BadRequest(
                "该节点存在子节点，不能修改节点类型".into(),
            ));
        }

        let input = self.build_input(draft, Some(id)).await?;
        self.menus
            .update_menu(id, &input)
            .await?
            .ok_or_else(|| AppError::NotFound("菜单节点不存在".into()))
    }

    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "menu.delete").await?;
        if self.menus.find_menu(id).await?.is_none() {
            return Err(AppError::NotFound("菜单节点不存在".into()));
        }
        if self.menus.count_menu_children(id).await? > 0 {
            return Err(AppError::BadRequest(
                "该节点存在子节点，请先删除子节点".into(),
            ));
        }
        if !self.menus.delete_menu(id).await? {
            return Err(AppError::NotFound("菜单节点不存在".into()));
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
            return Err(AppError::BadRequest("菜单名称已存在".into()));
        }

        if let Some(pid) = draft.pid {
            if exclude_id == Some(pid) {
                return Err(AppError::BadRequest("父级节点不能是自身".into()));
            }
            let parent = self
                .menus
                .find_menu(pid)
                .await?
                .ok_or_else(|| AppError::NotFound("父级节点不存在".into()))?;
            match kind.as_str() {
                "button" => {
                    if parent.kind != "menu" {
                        return Err(AppError::BadRequest("按钮只能挂在菜单节点下".into()));
                    }
                }
                _ => {
                    if parent.kind != "dir" {
                        return Err(AppError::BadRequest("目录/页面只能挂在目录节点下".into()));
                    }
                }
            }
        } else if kind == "button" {
            return Err(AppError::BadRequest("按钮必须挂在菜单节点下".into()));
        }

        if kind == "button" {
            let tool_id = draft
                .tool_id
                .ok_or_else(|| AppError::BadRequest("按钮必须绑定工具".into()))?;
            let tool = self
                .tools
                .find_tool(tool_id)
                .await?
                .ok_or_else(|| AppError::BadRequest("绑定的工具不存在".into()))?;
            if tool.status != "registered" {
                return Err(AppError::BadRequest("绑定的工具已停用".into()));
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
        return Err(AppError::BadRequest(
            "节点类型只能为 dir / menu / button".into(),
        ));
    }
    if draft.name.trim().is_empty() {
        return Err(AppError::BadRequest("菜单名称不能为空".into()));
    }
    if draft.title.trim().is_empty() {
        return Err(AppError::BadRequest("菜单标题不能为空".into()));
    }
    if draft.status != 0 && draft.status != 1 {
        return Err(AppError::BadRequest("状态只能为 0 或 1".into()));
    }
    if draft.sort < 0 {
        return Err(AppError::BadRequest("排序值不能为负数".into()));
    }
    if let Some(meta) = &draft.meta
        && !meta.is_object()
    {
        return Err(AppError::BadRequest("meta 必须为对象".into()));
    }

    let has_path = has_text(draft.path.as_deref());
    let has_component = has_text(draft.component_path.as_deref());

    match kind {
        "dir" => {
            if has_component {
                return Err(AppError::BadRequest("目录不能配置组件路径".into()));
            }
            if draft.tool_id.is_some() {
                return Err(AppError::BadRequest("目录不能绑定工具".into()));
            }
        }
        "menu" => {
            if !has_path || !has_component {
                return Err(AppError::BadRequest(
                    "菜单必须配置路由路径与组件路径".into(),
                ));
            }
            if draft.tool_id.is_some() {
                return Err(AppError::BadRequest("菜单不能绑定工具".into()));
            }
        }
        "button" => {
            if has_path || has_component {
                return Err(AppError::BadRequest("按钮不能配置路由或组件路径".into()));
            }
            if draft.tool_id.is_none() {
                return Err(AppError::BadRequest("按钮必须绑定工具".into()));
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
}
