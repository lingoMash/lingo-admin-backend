//! 工具暴露面：授权集合 ∩ 暴露面 ∩ 风险策略，产出模型可见的工具定义。
//!
//! 只做筛选与投影，不执行工具；真正调用仍走既有 `ToolGateway`（授权、校验、审计）。

#![allow(dead_code)] // L3.3 起由 tool_bridge 调用；契约先行，避免未接入前的未使用告警

use std::collections::BTreeMap;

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

/// 风险策略：高危工具只在显式开启后进入候选。
///
/// 该开关对所有调用者一致生效，超级管理员也不例外；`super_only` 只决定
/// 工具是否仅限超级管理员使用，不能作为绕过风险策略的依据。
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

/// 工具所属分组：名称首段。
pub fn tool_group(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// 工具组展示名；未知组回退组名。
pub fn tool_group_label(group: &str) -> &str {
    match group {
        "user" => "用户",
        "role" => "角色",
        "dept" => "部门",
        "post" => "岗位",
        "menu" => "菜单",
        "dict" => "字典",
        "config" => "配置",
        "log" => "日志",
        "file" => "文件",
        "tool" => "工具",
        "prompt" => "提示词",
        "online" => "在线用户",
        "notice" => "通知",
        "util" => "工具函数",
        _ => group,
    }
}

/// 渐进披露的目录提示：只列组名与数量，不展开工具定义。
pub fn build_tool_hint(tools: &[ToolDef]) -> Option<String> {
    if tools.is_empty() {
        return Some(
            "## 工具使用协议\n\
             本轮没有已授权的业务工具；若任务需要数据，请明确说明无法访问，不要编造。"
                .to_string(),
        );
    }
    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    for tool in tools {
        *groups.entry(tool_group(&tool.name)).or_default() += 1;
    }
    let catalog = groups
        .iter()
        .map(|(group, count)| format!("{}（{count}）", tool_group_label(group)))
        .collect::<Vec<_>>()
        .join("、");
    Some(format!(
        "## 工具使用协议\n\
         本轮可用工具按组披露：{catalog}。\n\
         需要具体工具时，先调用 tool.search 检索；再调用 tool.describe 获取参数结构；未披露的工具不要猜测参数。"
    ))
}

/// 计算模型可见的工具集合。
///
/// 入参 `tools` 应为调用者已授权且已注册的工具；本函数再收敛到 LLM 暴露面、
/// `super_only` 与风险策略。授权判定本身仍由调用方（`list_for_user`）完成。
///
/// `super_only` 仅决定工具是否向超级管理员以外的人隐藏；高危风险开关对所有
/// 调用者一致生效，避免超管会话绕过 `llm.expose_high_risk=false`。
pub fn exposed_tools(tools: &[Tool], is_super: bool, policy: &RiskPolicy) -> Vec<ToolDef> {
    let mut exposed: Vec<ToolDef> = tools
        .iter()
        .filter(|tool| tool.status == "registered")
        .filter(|tool| matches!(tool.exposure.as_str(), "llm" | "both"))
        .filter(|tool| is_super || !tool.super_only)
        .filter(|tool| policy.expose_high_risk || classify_risk(&tool.name) != ToolRisk::HighRisk)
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
            ("prompt.search", ToolRisk::ReadOnly),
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
    fn builds_grouped_tool_hint_without_schema() {
        let defs = vec![
            ToolDef {
                name: "user.list".to_string(),
                description: "用户列表".to_string(),
                input_schema: json!({ "type": "object" }),
            },
            ToolDef {
                name: "user.get".to_string(),
                description: "用户详情".to_string(),
                input_schema: json!({ "type": "object" }),
            },
            ToolDef {
                name: "role.list".to_string(),
                description: "角色列表".to_string(),
                input_schema: json!({ "type": "object" }),
            },
        ];
        let hint = build_tool_hint(&defs).unwrap();
        assert!(hint.contains("用户（2）"));
        assert!(hint.contains("角色（1）"));
        assert!(hint.contains("tool.search"));
        assert!(!hint.contains("inputSchema"));
        assert_eq!(tool_group("user.list"), "user");
        assert_eq!(tool_group_label("role"), "角色");
        assert_eq!(tool_group_label("unknown"), "unknown");
    }

    #[test]
    fn empty_tool_set_hint_explains_no_tools() {
        let hint = build_tool_hint(&[]).unwrap();
        assert!(hint.contains("没有已授权的业务工具"));
        assert!(!hint.contains("tool.search"));
    }

    #[test]
    fn super_does_not_bypass_high_risk_policy() {
        let tools = [
            tool("user.delete", "both", "registered", false),
            tool("system.reset", "both", "registered", true),
        ];
        let exposed = exposed_tools(&tools, true, &RiskPolicy::default());
        // 高危开关关闭时，超管同样只能看到非高危工具
        let names: Vec<&str> = exposed.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["system.reset"]);
        assert_eq!(exposed[0].input_schema, json!({ "type": "object" }));
        assert_eq!(exposed[0].description, "system.reset 描述");
    }

    #[test]
    fn super_sees_high_risk_when_policy_enabled() {
        let tools = [
            tool("user.delete", "both", "registered", false),
            tool("system.reset", "both", "registered", true),
        ];
        let policy = RiskPolicy {
            expose_high_risk: true,
        };
        let exposed = exposed_tools(&tools, true, &policy);
        // 工具按名称排序，保证 system 前缀稳定
        let names: Vec<&str> = exposed.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["system.reset", "user.delete"]);
    }
}
