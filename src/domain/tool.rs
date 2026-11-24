use std::collections::HashSet;

use async_trait::async_trait;

/// 工具领域模型（对齐大模型 function calling 描述）
// schema / route / version 等字段随工具管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Tool {
    pub id: i64,
    pub name: String,
    /// 功能模块：取工具名首段（如 `user.create` → `user`）
    pub module: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub output_schema: Option<serde_json::Value>,
    /// llm | api | both
    pub exposure: String,
    pub route: Option<String>,
    pub source: String,
    pub version: String,
    pub status: String,
    /// 仅超级管理员可用，不进入角色授权池
    pub super_only: bool,
}

/// 代码注册表中的工具声明：只描述能力，不产生授权。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub output_schema: Option<serde_json::Value>,
    /// llm | api | both
    pub exposure: String,
    pub route: Option<String>,
    pub version: String,
    pub super_only: bool,
}

/// 库内现有工具的对账视图。
#[derive(Debug, Clone)]
pub struct ToolRegistryEntry {
    pub name: String,
    pub source: String,
}

/// 对账计划：补登代码有库无的工具，刷新已存在工具的描述，停用库有代码无的代码注册工具。
#[derive(Debug, Clone, Default)]
pub struct ReconcilePlan {
    pub inserts: Vec<ToolSpec>,
    pub updates: Vec<ToolSpec>,
    pub disable: Vec<String>,
}

/// 计算启动对账动作。
///
/// - 代码有库无：补登（调用方以 registered 状态、零授权写入）
/// - 代码与库都有且来源为代码注册：刷新描述与 schema，保留库内启停状态与授权
/// - 库有代码无且来源为代码注册：停用
/// - `source=manual` 的外部工具不由代码注册表管理，始终保留、不被覆盖
pub fn plan_reconcile(code: &[ToolSpec], existing: &[ToolRegistryEntry]) -> ReconcilePlan {
    let existing_names: HashSet<&str> = existing.iter().map(|e| e.name.as_str()).collect();
    let macro_names: HashSet<&str> = existing
        .iter()
        .filter(|entry| entry.source == "macro")
        .map(|entry| entry.name.as_str())
        .collect();
    let code_names: HashSet<&str> = code.iter().map(|spec| spec.name.as_str()).collect();

    let inserts = code
        .iter()
        .filter(|spec| !existing_names.contains(spec.name.as_str()))
        .cloned()
        .collect();
    let updates = code
        .iter()
        .filter(|spec| macro_names.contains(spec.name.as_str()))
        .cloned()
        .collect();
    let disable = existing
        .iter()
        .filter(|entry| entry.source == "macro" && !code_names.contains(entry.name.as_str()))
        .map(|entry| entry.name.clone())
        .collect();

    ReconcilePlan {
        inserts,
        updates,
        disable,
    }
}

/// 工具清单查询条件；未设置的字段不参与过滤。
#[derive(Debug, Clone, Default)]
pub struct ToolQuery {
    /// 名称或描述模糊匹配
    pub keyword: Option<String>,
    /// llm | api | both
    pub exposure: Option<String>,
    /// registered | disabled；None 表示不限
    pub status: Option<String>,
}

/// 工具分页查询：过滤条件 + 以功能模块为单位的分页参数。
#[derive(Debug, Clone)]
pub struct ToolPageQuery {
    pub filter: ToolQuery,
    /// 页号，从 1 开始
    pub page: i64,
    /// 每页模块数
    pub page_size: i64,
}

/// 一个功能模块下的全部工具。
#[derive(Debug, Clone)]
pub struct ToolModuleGroup {
    pub module: String,
    pub tools: Vec<Tool>,
}

/// 模块维度分页结果：total 为模块总数。
#[derive(Debug, Clone, Default)]
pub struct ToolModulePage {
    pub total: i64,
    pub groups: Vec<ToolModuleGroup>,
}

#[async_trait]
pub trait ToolRepository: Send + Sync {
    async fn list_registered(&self) -> anyhow::Result<Vec<Tool>>;

    /// 管理视图：按名称 / 暴露面 / 状态筛选，按功能模块分组分页。
    async fn page_grouped(&self, query: &ToolPageQuery) -> anyhow::Result<ToolModulePage>;

    async fn find_tool(&self, id: i64) -> anyhow::Result<Option<Tool>>;

    /// 按唯一名称查找（含停用工具，供网关判定使用）。
    async fn find_by_name(&self, name: &str) -> anyhow::Result<Option<Tool>>;

    /// 用户经角色授权可调用的工具（仅 registered）
    async fn list_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Tool>>;

    /// 启停工具；返回是否命中目标行。
    async fn update_status(&self, id: i64, status: &str) -> anyhow::Result<bool>;

    /// 删除已停用工具；返回是否命中目标行。
    async fn delete(&self, id: i64) -> anyhow::Result<bool>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(name: &str, super_only: bool) -> ToolSpec {
        ToolSpec {
            name: name.to_string(),
            description: format!("{name} 描述"),
            input_schema: json!({"type": "object"}),
            output_schema: None,
            exposure: "api".to_string(),
            route: None,
            version: "0.1.0".to_string(),
            super_only,
        }
    }

    fn entry(name: &str, source: &str) -> ToolRegistryEntry {
        ToolRegistryEntry {
            name: name.to_string(),
            source: source.to_string(),
        }
    }

    #[test]
    fn adds_code_tools_missing_from_registry() {
        let plan = plan_reconcile(&[spec("user.create", false)], &[]);
        assert_eq!(plan.inserts.len(), 1);
        assert_eq!(plan.inserts[0].name, "user.create");
        assert!(plan.updates.is_empty());
        assert!(plan.disable.is_empty());
    }

    #[test]
    fn disables_only_macro_tools_absent_from_code() {
        let code = [spec("user.create", false)];
        let existing = [
            entry("user.create", "macro"),
            entry("legacy.export", "macro"),
            entry("external.sync", "manual"),
        ];
        let plan = plan_reconcile(&code, &existing);
        assert!(plan.inserts.is_empty(), "库内已有的工具不重复补登");
        assert_eq!(plan.updates.len(), 1, "已存在的代码工具刷新描述");
        assert_eq!(plan.disable, vec!["legacy.export".to_string()]);
    }

    #[test]
    fn refresh_keeps_manager_status_and_grants() {
        let code = [spec("user.create", false)];
        let existing = [entry("user.create", "macro")];
        let plan = plan_reconcile(&code, &existing);
        assert!(
            plan.inserts.is_empty(),
            "已存在的工具交给管理员启停，不重复补登"
        );
        assert_eq!(plan.updates[0].name, "user.create");
        assert!(plan.disable.is_empty());
    }

    #[test]
    fn manual_tools_are_never_overwritten() {
        let code = [spec("external.sync", false)];
        let existing = [entry("external.sync", "manual")];
        let plan = plan_reconcile(&code, &existing);
        assert!(plan.inserts.is_empty());
        assert!(plan.updates.is_empty(), "手工工具不受代码注册表刷新");
        assert!(plan.disable.is_empty());
    }
}
