//! 工具暴露面：授权集合 ∩ 暴露面 ∩ 风险策略，产出模型可见的工具定义。
//!
//! 只做筛选与投影，不执行工具；真正调用仍走既有 `ToolGateway`（授权、校验、审计）。

#![allow(dead_code)] // L3.3 起由 tool_bridge 调用；契约先行，避免未接入前的未使用告警

use crate::domain::tool::Tool;

/// 模型可见的工具定义：与 function calling 的描述结构同构。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDef {
    /// 工具名
    pub name: String,
    /// 功能描述
    pub description: String,
    /// 入参 JSON Schema
    pub input_schema: serde_json::Value,
}

/// 工具风险等级：决定是否默认暴露给模型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRisk {
    /// 只读，自动执行
    ReadOnly,
    /// 低危写，自动执行并留审计
    LowRisk,
    /// 高危写，默认不暴露
    HighRisk,
}

/// 风险策略：高危工具只在显式开启后进入候选；super 不受限。
#[derive(Debug, Clone, Copy, Default)]
pub struct RiskPolicy {
    /// 是否向模型暴露高危工具（需配合审批流）
    pub expose_high_risk: bool,
}

/// 按工具名末段动作判定风险等级。
///
/// 高风险集合与 `docs/llm-module.md` §4.3 对齐：删除、重置密码、授权、数据范围。
pub fn classify_risk(name: &str) -> ToolRisk {
    let action = name.rsplit('.').next().unwrap_or(name);
    match action {
        "delete" | "reset_password" | "grant" | "data_scope" => ToolRisk::HighRisk,
        "create" | "update" | "status" | "push" | "upload" | "default" | "settings" | "test"
        | "move" | "bind" | "unbind" | "import" | "sync" | "reset" | "assign" | "send" => {
            ToolRisk::LowRisk
        }
        _ => ToolRisk::ReadOnly,
    }
}

/// 计算模型可见的工具集合。
///
/// 入参 `tools` 应为调用者已授权且已注册的工具；本函数再收敛到 LLM 暴露面、
/// `super_only` 与风险策略。授权判定本身仍由调用方（`list_for_user`）完成。
pub fn exposed_tools(tools: &[Tool], is_super: bool, policy: &RiskPolicy) -> Vec<ToolDef> {
    let mut exposed: Vec<ToolDef> = tools
        .iter()
        .filter(|tool| tool.status == "registered")
        .filter(|tool| matches!(tool.exposure.as_str(), "llm" | "both"))
        .filter(|tool| is_super || !tool.super_only)
        .filter(|tool| {
            is_super || policy.expose_high_risk || classify_risk(&tool.name) != ToolRisk::HighRisk
        })
        .map(|tool| ToolDef {
            name: tool.name.clone(),
            description: tool.description.clone(),
            input_schema: tool.input_schema.clone(),
        })
        .collect();
    // 工具 schema 参与 system 前缀缓存：固定按名称排序，避免库返回顺序变化
    exposed.sort_by(|left, right| left.name.cmp(&right.name));
    exposed
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn tool(name: &str, exposure: &str, status: &str, super_only: bool) -> Tool {
        Tool {
            id: 1,
            name: name.to_string(),
            module: name.split('.').next().unwrap_or(name).to_string(),
            description: format!("{name} 描述"),
            input_schema: json!({ "type": "object" }),
            output_schema: None,
            exposure: exposure.to_string(),
            route: None,
            source: "macro".to_string(),
            version: "0.1.0".to_string(),
            status: status.to_string(),
            super_only,
        }
    }

    #[test]
    fn classifies_risk_by_tool_action() {
        let cases = [
            ("user.list", ToolRisk::ReadOnly),
            ("user.create", ToolRisk::LowRisk),
            ("user.delete", ToolRisk::HighRisk),
            ("user.reset_password", ToolRisk::HighRisk),
            ("role.grant", ToolRisk::HighRisk),
            ("role.data_scope", ToolRisk::HighRisk),
            ("message.push", ToolRisk::LowRisk),
            ("file.upload", ToolRisk::LowRisk),
            ("storage.test", ToolRisk::LowRisk),
            ("file.read", ToolRisk::ReadOnly),
            ("file.text.create", ToolRisk::LowRisk),
            ("util.compute", ToolRisk::ReadOnly),
        ];
        for (name, expected) in cases {
            assert_eq!(classify_risk(name), expected, "工具：{name}");
        }
    }

    #[test]
    fn filters_by_exposure_and_status() {
        let tools = [
            tool("user.list", "llm", "registered", false),
            tool("user.create", "both", "registered", false),
            tool("file.upload", "api", "registered", false),
            tool("menu.list", "llm", "disabled", false),
        ];
        let exposed = exposed_tools(&tools, false, &RiskPolicy::default());
        let names: Vec<&str> = exposed.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["user.create", "user.list"]);
    }

    #[test]
    fn hides_super_only_and_high_risk_by_default() {
        let tools = [
            tool("user.list", "both", "registered", false),
            tool("user.delete", "both", "registered", false),
            tool("system.reset", "both", "registered", true),
        ];
        let exposed = exposed_tools(&tools, false, &RiskPolicy::default());
        let names: Vec<&str> = exposed.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["user.list"]);
    }

    #[test]
    fn high_risk_enters_candidate_when_policy_enabled() {
        let tools = [
            tool("user.delete", "both", "registered", false),
            tool("system.reset", "both", "registered", true),
        ];
        let policy = RiskPolicy {
            expose_high_risk: true,
        };
        let exposed = exposed_tools(&tools, false, &policy);
        let names: Vec<&str> = exposed.iter().map(|item| item.name.as_str()).collect();
        // 高危写开启后可进入候选，但 super_only 仍不进入普通角色
        assert_eq!(names, vec!["user.delete"]);
    }

    #[test]
    fn super_sees_every_registered_llm_tool() {
        let tools = [
            tool("user.delete", "both", "registered", false),
            tool("system.reset", "both", "registered", true),
        ];
        let exposed = exposed_tools(&tools, true, &RiskPolicy::default());
        assert_eq!(exposed.len(), 2);
        // 工具按名称排序，保证 system 前缀稳定
        let names: Vec<&str> = exposed.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["system.reset", "user.delete"]);
        assert_eq!(exposed[0].input_schema, json!({ "type": "object" }));
        assert_eq!(exposed[0].description, "system.reset 描述");
    }
}
