//! 岗位能力画像模板：精选自 agency-agents-zh，按关键词匹配后确定性装配草稿。
//!
//! 边界：
//! - 只做词面匹配与文本装配，不调用模型、不读写数据库；
//! - 模板随二进制编译，不依赖外部仓库路径；
//! - 输入是岗位的公开配置（名称与说明），输出是未发布的提示词草稿。

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::domain::{Post, PromptDraft};

/// 编译期嵌入的精选模板。
const TEMPLATE_JSON: &str = include_str!("../../resources/agent_templates.json");

/// 岗位职责段长度上限：与 pinned 4000 token 上限对齐，给画像与工具目录留余量。
const DUTY_MAX_CHARS: usize = 1200;

/// 能力画像段长度上限。
const PROFILE_MAX_CHARS: usize = 900;

/// 输出要求段长度上限。
const STYLE_MAX_CHARS: usize = 200;

/// 单个模板的岗位能力画像。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTemplate {
    /// 稳定标识
    pub code: String,
    /// 展示名称
    pub name: String,
    /// 一句话能力概括
    pub summary: String,
    /// 词面匹配关键词
    pub keywords: Vec<String>,
    /// 核心职责
    pub responsibilities: Vec<String>,
    /// 关键规则
    pub rules: Vec<String>,
    /// 典型交付物
    pub deliverables: Vec<String>,
    /// 沟通与输出风格
    pub style: String,
    /// 建议的只读工具清单
    pub suggested_tools: Vec<String>,
}

/// 模板文件外壳。
#[derive(Debug, Deserialize)]
struct TemplateFile {
    templates: Vec<AgentTemplate>,
}

/// 匹配结果：模板与得分。
#[derive(Debug, Clone)]
pub struct TemplateCandidate {
    /// 命中的模板
    pub template: AgentTemplate,
    /// 关键词命中得分
    pub score: i32,
}

/// 按岗位名称与说明匹配候选模板，得分从高到低。
pub fn candidates(post_name: &str, description: &str, limit: usize) -> Vec<TemplateCandidate> {
    let haystack = format!("{post_name}\n{description}").to_lowercase();
    let name = post_name.trim().to_lowercase();
    let mut matched: Vec<TemplateCandidate> = templates()
        .iter()
        .filter_map(|template| {
            let mut score = 0;
            for keyword in &template.keywords {
                let keyword = keyword.trim().to_lowercase();
                if !keyword.is_empty() && haystack.contains(&keyword) {
                    score += 1;
                }
            }
            if !name.is_empty() && template.name.to_lowercase() == name {
                score += 3;
            }
            (score > 0).then(|| TemplateCandidate {
                template: template.clone(),
                score,
            })
        })
        .collect();
    matched.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.template.code.cmp(&right.template.code))
    });
    matched.truncate(limit);
    matched
}

/// 由岗位说明与可选模板装配提示词草稿；草稿默认停用，等待人工修订后启用。
pub fn compose_draft(post: &Post, candidate: Option<&TemplateCandidate>) -> PromptDraft {
    let template = candidate.map(|candidate| &candidate.template);
    let system_content = compose_system(post, template);
    let tool_whitelist = template
        .map(|template| template.suggested_tools.clone())
        .unwrap_or_default();
    PromptDraft {
        code: Some(format!("post_agent_{}", post.id)),
        name: truncate(&format!("{}助手", post.name.trim()), 128),
        description: Some(truncate(
            &format!("由岗位「{}」说明生成", post.name.trim()),
            200,
        )),
        system_content,
        user_content: String::new(),
        custom_variables: BTreeMap::new(),
        post_id: Some(post.id),
        tool_whitelist: Some(tool_whitelist),
        status: 0,
    }
}

/// 装配系统提示词：身份、岗位职责、能力画像、边界、工具协议与输出要求。
fn compose_system(post: &Post, template: Option<&AgentTemplate>) -> String {
    let mut system = String::new();
    system.push_str(&format!(
        "你是「{}」岗位的智能助手。\n\n",
        truncate(post.name.trim(), 64)
    ));
    system.push_str("## 岗位职责\n");
    system.push_str(&truncate(post.description.trim(), DUTY_MAX_CHARS));

    if let Some(template) = template {
        let mut profile = format!("参考角色：{}——{}\n", template.name, template.summary);
        push_section(&mut profile, "核心职责", &template.responsibilities);
        push_section(&mut profile, "关键规则", &template.rules);
        push_section(&mut profile, "交付物", &template.deliverables);
        system.push_str("\n\n## 能力画像\n");
        system.push_str(&truncate(profile.trim(), PROFILE_MAX_CHARS));
    }

    system.push_str(
        "\n\n## 工作边界\n\
         - 只使用已授权工具；没有工具结果时明确说明无法完成。\n\
         - 不编造数据，不越权承诺。\n\
         - 写操作前说明影响并等待用户确认。\n\n\
         ## 工具使用\n\
         - 先调用 tool.search 检索可用工具，再用 tool.describe 获取参数结构。\n\
         - 未披露的工具不要猜测参数。\n\n\
         ## 输出要求\n",
    );
    let style = template
        .map(|template| template.style.trim())
        .filter(|style| !style.is_empty())
        .unwrap_or("先给结论，再给依据；列出使用了哪些工具与数据来源。");
    system.push_str(&truncate(style, STYLE_MAX_CHARS));
    system
}

/// 追加一个列表小节；空列表直接跳过。
fn push_section(target: &mut String, title: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    target.push_str(title);
    target.push('\n');
    for item in items {
        target.push_str("- ");
        target.push_str(item.trim());
        target.push('\n');
    }
}

/// 按字符截断并标注省略。
fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

/// 模板只解析一次；解析失败时记录错误并退化为空集合。
fn templates() -> &'static [AgentTemplate] {
    static TEMPLATES: OnceLock<Vec<AgentTemplate>> = OnceLock::new();
    TEMPLATES.get_or_init(
        || match serde_json::from_str::<TemplateFile>(TEMPLATE_JSON) {
            Ok(file) => file.templates,
            Err(error) => {
                tracing::error!(error = %error, "岗位模板解析失败，草稿将退化为岗位说明");
                Vec::new()
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    fn post() -> Post {
        Post {
            id: 42,
            name: "系统管理员".to_string(),
            description: "负责账号、角色、部门与操作日志的日常管理，处理工单并保证 SLA。"
                .to_string(),
            sort: 0,
            status: 1,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn loads_curated_templates() {
        assert!(!templates().is_empty(), "编译期模板必须可用");
        assert!(templates().iter().all(|template| !template.code.is_empty()));
    }

    #[test]
    fn matches_it_service_manager_by_keywords() {
        let matched = candidates(&post().name, &post().description, 3);
        assert!(!matched.is_empty());
        assert_eq!(matched[0].template.code, "it-service-manager");
        assert!(matched[0].score > 0);
    }

    #[test]
    fn composes_disabled_draft_with_post_binding() {
        let matched = candidates(&post().name, &post().description, 1);
        let draft = compose_draft(&post(), matched.first());
        assert_eq!(draft.post_id, Some(42));
        assert_eq!(draft.status, 0, "草稿默认停用，避免直接生效");
        assert_eq!(draft.code.as_deref(), Some("post_agent_42"));
        assert!(draft.system_content.contains("系统管理员"));
        assert!(draft.system_content.contains("## 岗位职责"));
        assert!(draft.system_content.contains("tool.search"));
        assert!(!draft.tool_whitelist.as_ref().unwrap().is_empty());
    }

    #[test]
    fn falls_back_to_generic_draft_without_match() {
        let draft = compose_draft(&post(), None);
        assert!(draft.system_content.contains("工作边界"));
        assert!(
            draft.tool_whitelist.as_ref().unwrap().is_empty(),
            "无匹配模板时不自动放开工具"
        );
    }

    #[test]
    fn truncates_overlong_description() {
        let mut long = post();
        long.description = "职".repeat(DUTY_MAX_CHARS + 50);
        let draft = compose_draft(&long, None);
        assert!(draft.system_content.contains('…'));
        assert!(draft.system_content.chars().count() < DUTY_MAX_CHARS + 500);
    }

    #[test]
    fn composed_system_stays_below_pinned_budget() {
        let mut long = post();
        long.name = "系统管理员".repeat(10);
        long.description = "职".repeat(DUTY_MAX_CHARS + 100);
        let matched = candidates(&long.name, &long.description, 1);
        let draft = compose_draft(&long, matched.first());
        let tokens = crate::domain::llm::estimate_text_tokens(&draft.system_content);
        assert!(
            tokens <= 3400,
            "system 约 {tokens} token，需给安全声明与工具目录留出余量"
        );
    }
}
