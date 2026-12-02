use crate::domain::{DictEntry, DictItem, DictRepository, DictType, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};

/// 字典类型新增/编辑草稿。
#[derive(Debug, Clone)]
pub struct DictTypeDraft {
    /// 字典编码，字母开头且全局唯一
    pub code: String,
    /// 字典名称
    pub name: String,
    /// 状态：1 启用，0 停用
    pub status: i16,
    /// 备注，可为空
    pub remark: Option<String>,
}

/// 字典项新增/编辑草稿。
#[derive(Debug, Clone)]
pub struct DictItemDraft {
    /// 所属字典类型 id
    pub type_id: i64,
    /// 字典标签
    pub label: String,
    /// 字典值，同一类型下唯一
    pub value: String,
    /// 排序值，不能为负
    pub sort: i32,
    /// 状态：1 启用，0 停用
    pub status: i16,
    /// 备注，可为空
    pub remark: Option<String>,
}

/// 字典领域服务：集中承载字典编码、状态、排序与唯一性规则。
pub struct DictService<'a> {
    dicts: &'a dyn DictRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> DictService<'a> {
    /// 绑定字典与工具仓储。
    pub fn new(dicts: &'a dyn DictRepository, tools: &'a dyn ToolRepository) -> Self {
        Self { dicts, tools }
    }

    /// 字典类型清单，需字典类型读取工具授权。
    pub async fn list_types(&self, caller: &CallerContext) -> Result<Vec<DictType>, AppError> {
        ensure_tool(caller, self.tools, "dict.type.list").await?;
        Ok(self.dicts.list_dict_types().await?)
    }

    /// 按 id 查询字典类型详情。
    pub async fn get_type(&self, caller: &CallerContext, id: i64) -> Result<DictType, AppError> {
        ensure_tool(caller, self.tools, "dict.type.get").await?;
        self.dicts
            .find_dict_type(id)
            .await?
            .ok_or_else(|| AppError::not_found("dict.not_found", "字典类型不存在"))
    }

    /// 新增字典类型，编码与名称校验后落库。
    pub async fn create_type(
        &self,
        caller: &CallerContext,
        draft: &DictTypeDraft,
    ) -> Result<DictType, AppError> {
        ensure_tool(caller, self.tools, "dict.type.create").await?;
        let code = validate_code(&draft.code)?;
        let name = validate_required(&draft.name, "字典名称")?;
        validate_status(draft.status)?;

        if self.dicts.find_dict_type_by_code(&code).await?.is_some() {
            return Err(AppError::bad_request("dict.code_exists", "字典编码已存在"));
        }

        Ok(self
            .dicts
            .create_dict_type(&code, &name, draft.status, draft.remark.as_deref())
            .await?)
    }

    /// 编辑字典类型；编码不可修改。
    pub async fn update_type(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &DictTypeDraft,
    ) -> Result<DictType, AppError> {
        ensure_tool(caller, self.tools, "dict.type.update").await?;
        let name = validate_required(&draft.name, "字典名称")?;
        validate_status(draft.status)?;

        self.dicts
            .update_dict_type(id, &name, draft.status, draft.remark.as_deref())
            .await?
            .ok_or_else(|| AppError::not_found("dict.not_found", "字典类型不存在"))
    }

    /// 删除字典类型。
    pub async fn delete_type(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "dict.type.delete").await?;
        if !self.dicts.delete_dict_type(id).await? {
            return Err(AppError::not_found("dict.not_found", "字典类型不存在"));
        }
        Ok(())
    }

    /// 全部启用的字典项，供前端下拉数据使用。
    pub async fn list_enabled_entries(&self) -> anyhow::Result<Vec<DictEntry>> {
        self.dicts.list_enabled_dict_entries().await
    }

    /// 按字典编码读取启用的字典项。
    pub async fn list_by_code(&self, code: Option<&str>) -> Result<Vec<DictItem>, AppError> {
        let code = code
            .map(str::trim)
            .filter(|code| !code.is_empty())
            .ok_or_else(|| AppError::bad_request("dict.code_required", "字典编码不能为空"))?;
        Ok(self.dicts.list_enabled_dict_items(code).await?)
    }

    /// 指定字典类型下的字典项清单。
    pub async fn list_items(
        &self,
        caller: &CallerContext,
        type_id: i64,
    ) -> Result<Vec<DictItem>, AppError> {
        ensure_tool(caller, self.tools, "dict.item.list").await?;
        if self.dicts.find_dict_type(type_id).await?.is_none() {
            return Err(AppError::not_found("dict.not_found", "字典类型不存在"));
        }
        Ok(self.dicts.list_dict_items(type_id).await?)
    }

    /// 在指定类型下新增字典项。
    pub async fn create_item(
        &self,
        caller: &CallerContext,
        draft: &DictItemDraft,
    ) -> Result<DictItem, AppError> {
        ensure_tool(caller, self.tools, "dict.item.create").await?;
        let label = validate_required(&draft.label, "字典标签")?;
        let value = validate_required(&draft.value, "字典值")?;
        validate_status(draft.status)?;
        validate_sort(draft.sort)?;

        if self.dicts.find_dict_type(draft.type_id).await?.is_none() {
            return Err(AppError::not_found("dict.not_found", "字典类型不存在"));
        }
        if self
            .dicts
            .dict_item_value_exists(draft.type_id, &value, None)
            .await?
        {
            return Err(AppError::bad_request(
                "dict.item_exists",
                "该字典类型下字典值已存在",
            ));
        }

        Ok(self
            .dicts
            .create_dict_item(
                draft.type_id,
                &label,
                &value,
                draft.sort,
                draft.status,
                draft.remark.as_deref(),
            )
            .await?)
    }

    /// 编辑字典项，同一类型下字典值唯一。
    pub async fn update_item(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &DictItemDraft,
    ) -> Result<DictItem, AppError> {
        ensure_tool(caller, self.tools, "dict.item.update").await?;
        let label = validate_required(&draft.label, "字典标签")?;
        let value = validate_required(&draft.value, "字典值")?;
        validate_status(draft.status)?;
        validate_sort(draft.sort)?;

        if self
            .dicts
            .dict_item_value_exists(draft.type_id, &value, Some(id))
            .await?
        {
            return Err(AppError::bad_request(
                "dict.item_exists",
                "该字典类型下字典值已存在",
            ));
        }

        self.dicts
            .update_dict_item(
                id,
                &label,
                &value,
                draft.sort,
                draft.status,
                draft.remark.as_deref(),
            )
            .await?
            .ok_or_else(|| AppError::not_found("dict.item_not_found", "字典项不存在"))
    }

    /// 删除字典项。
    pub async fn delete_item(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "dict.item.delete").await?;
        if !self.dicts.delete_dict_item(id).await? {
            return Err(AppError::not_found("dict.item_not_found", "字典项不存在"));
        }
        Ok(())
    }
}

fn validate_required(raw: &str, field: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("{field}不能为空"),
        ));
    }
    Ok(value.to_string())
}

/// 字典编码：字母开头，允许字母、数字、下划线、点、短横线。
fn validate_code(raw: &str) -> Result<String, AppError> {
    let code = raw.trim();
    let mut chars = code.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => {
            return Err(AppError::bad_request(
                "dict.code_invalid",
                "字典编码需以字母开头，仅可包含字母、数字、下划线、点与短横线",
            ));
        }
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return Err(AppError::bad_request(
            "dict.code_invalid",
            "字典编码需以字母开头，仅可包含字母、数字、下划线、点与短横线",
        ));
    }
    Ok(code.to_string())
}

fn validate_status(status: i16) -> Result<(), AppError> {
    if status != 0 && status != 1 {
        return Err(AppError::bad_request(
            "user.status_invalid",
            "状态只能为 0 或 1",
        ));
    }
    Ok(())
}

fn validate_sort(sort: i32) -> Result<(), AppError> {
    if sort < 0 {
        return Err(AppError::bad_request(
            "common.invalid_sort",
            "排序值不能为负数",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dict_code_accepts_expected_formats() {
        assert!(validate_code("gender").is_ok());
        assert!(validate_code("common_status").is_ok());
        assert!(validate_code("tool.exposure").is_ok());
        assert!(validate_code("data-scope").is_ok());
    }

    #[test]
    fn dict_code_rejects_invalid_formats() {
        assert!(validate_code("").is_err());
        assert!(validate_code("1gender").is_err());
        assert!(validate_code("_gender").is_err());
        assert!(validate_code("gen der").is_err());
        assert!(validate_code("gender/").is_err());
    }

    #[test]
    fn status_only_accepts_zero_or_one() {
        assert!(validate_status(0).is_ok());
        assert!(validate_status(1).is_ok());
        assert!(validate_status(2).is_err());
        assert!(validate_status(-1).is_err());
    }

    #[test]
    fn required_field_trims_and_rejects_blank() {
        assert_eq!(validate_required("  male  ", "标签").unwrap(), "male");
        assert!(matches!(
            validate_required("   ", "标签"),
            Err(AppError::BadRequest(_))
        ));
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

    fn type_draft(id: i64) -> DictTypeDraft {
        DictTypeDraft {
            code: format!("pg_dict_{id}"),
            name: "授权测试字典".into(),
            status: 1,
            remark: None,
        }
    }

    #[tokio::test]
    async fn dict_writes_require_tool_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = DictService::new(&store, &store);

        // 无任何授权：默认拒绝
        let outsider = caller(ids.next_id().unwrap());
        let draft = type_draft(ids.next_id().unwrap());
        assert!(matches!(
            service.create_type(&outsider, &draft).await,
            Err(AppError::Forbidden(_))
        ));

        // 授予 dict.type.create：可新增但不可删除
        let creator_id = test_db::user_with_tools(&pool, &ids, &["dict.type.create"]).await;
        let creator = caller(creator_id);
        let created = service.create_type(&creator, &draft).await.unwrap();
        assert!(matches!(
            service.delete_type(&creator, created.id).await,
            Err(AppError::Forbidden(_))
        ));

        // 授予 dict.type.delete：可删除
        let deleter_id = test_db::user_with_tools(&pool, &ids, &["dict.type.delete"]).await;
        let deleter = caller(deleter_id);
        service.delete_type(&deleter, created.id).await.unwrap();

        // profile 工具清单与授权判定同源
        let creator_tools: Vec<String> = store
            .list_for_user(creator_id)
            .await
            .unwrap()
            .into_iter()
            .map(|tool| tool.name)
            .collect();
        assert_eq!(creator_tools, ["dict.type.create"]);
        let deleter_tools: Vec<String> = store
            .list_for_user(deleter_id)
            .await
            .unwrap()
            .into_iter()
            .map(|tool| tool.name)
            .collect();
        assert_eq!(deleter_tools, ["dict.type.delete"]);

        // super 跳过授权判定
        let super_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let super_draft = type_draft(ids.next_id().unwrap());
        service
            .create_type(&super_caller, &super_draft)
            .await
            .unwrap();
    }
}
