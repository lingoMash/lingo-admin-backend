//! 提示词领域：主表 / 版本快照契约，变量注册表与解析、校验、渲染纯函数。
//!
//! 边界：
//! - 变量替换是**单次非递归**的：变量值里出现 `{{...}}` 不会被再次展开；
//! - 系统提示禁止引用用户可控字段（昵称）与实时时间，避免提示注入与缓存失效；
//! - 校验与渲染共用同一套解析结果，预览与线上行为一致。

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 系统提示词长度上限（字符）。
pub const SYSTEM_MAX_CHARS: usize = 8000;
/// 用户提示词长度上限（字符）。
pub const USER_MAX_CHARS: usize = 4000;
/// 单个变量值长度上限（字符）。
pub const VARIABLE_VALUE_MAX_CHARS: usize = 200;
/// 自定义变量数量上限。
pub const CUSTOM_VARIABLE_MAX: usize = 20;
/// 提示词名称长度上限（字符）。
pub const NAME_MAX_CHARS: usize = 128;
/// 提示词描述长度上限（字符）。
pub const DESCRIPTION_MAX_CHARS: usize = 1000;
/// 提示词编码长度上限（字符）。
pub const CODE_MAX_CHARS: usize = 64;
/// 输出 JSON Schema 序列化后的字节上限。
pub const OUTPUT_SCHEMA_MAX_BYTES: usize = 8192;
/// 回填给模型的契约错误摘要长度上限（字符）。
const OUTPUT_ERROR_MAX_CHARS: usize = 300;

/// 工具策略：控制该提示词版本是否向模型暴露工具。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolMode {
    /// 按工具白名单与授权正常暴露（默认）
    #[default]
    Auto,
    /// 不向模型暴露任何工具，只允许直接作答
    None,
}

impl ToolMode {
    /// 落库 / 接口字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::None => "none",
        }
    }

    /// 解析字符串；未知值返回 None，由调用方决定报错或降级。
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// 输出契约：可选 JSON Schema 与工具策略。
///
/// 空契约（无 schema + `auto`）等价于不约束，行为与历史版本一致；
/// schema 只约束最终回复的正文，不约束工具调用参数。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputContract {
    /// 最终回复需满足的 JSON Schema；None 表示不校验格式
    pub schema: Option<Value>,
    /// 工具暴露策略
    pub tool_mode: ToolMode,
}

/// 提示词正文所属通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptSection {
    /// 系统提示词：进入 system 角色，只允许稳定字段
    System,
    /// 用户提示词：每轮前置拼接到最后一条用户消息
    User,
}

impl PromptSection {
    /// 通道中文名：用于校验报错。
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "系统提示词",
            Self::User => "用户提示词",
        }
    }

    /// 长度上限。
    pub fn max_chars(self) -> usize {
        match self {
            Self::System => SYSTEM_MAX_CHARS,
            Self::User => USER_MAX_CHARS,
        }
    }
}

/// 内置变量来源分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableSource {
    /// 当前用户身份
    User,
    /// 服务端时间
    Time,
}

/// 内置变量元数据：前端「插入变量」与校验共用。
#[derive(Debug, Clone)]
pub struct BuiltinVariable {
    /// 变量名，不含花括号
    pub name: &'static str,
    /// 展示名称
    pub label: &'static str,
    /// 示例值
    pub example: &'static str,
    /// 来源分组
    pub source: VariableSource,
    /// 是否允许用于系统提示
    pub system_allowed: bool,
    /// 说明
    pub description: &'static str,
}

/// 内置变量注册表：顺序即前端展示顺序。
pub const BUILTIN_VARIABLES: &[BuiltinVariable] = &[
    BuiltinVariable {
        name: "user_name",
        label: "登录账号",
        example: "admin",
        source: VariableSource::User,
        system_allowed: true,
        description: "管理员维护的登录账号，用户不可修改",
    },
    BuiltinVariable {
        name: "nickname",
        label: "昵称",
        example: "管理员",
        source: VariableSource::User,
        system_allowed: false,
        description: "用户可自行修改，禁止进入系统提示",
    },
    BuiltinVariable {
        name: "dept_name",
        label: "部门名称",
        example: "研发部",
        source: VariableSource::User,
        system_allowed: true,
        description: "当前用户所属部门",
    },
    BuiltinVariable {
        name: "post_name",
        label: "岗位名称",
        example: "后端工程师",
        source: VariableSource::User,
        system_allowed: true,
        description: "当前用户岗位；未配置时为空串",
    },
    BuiltinVariable {
        name: "today",
        label: "当前日期",
        example: "2026-11-29",
        source: VariableSource::Time,
        system_allowed: true,
        description: "服务端日期（Asia/Shanghai），每天变化一次",
    },
    BuiltinVariable {
        name: "now",
        label: "当前时间",
        example: "2026-11-29 15:04:05",
        source: VariableSource::Time,
        system_allowed: false,
        description: "每秒变化，禁止进入系统提示",
    },
];

/// 按名称查内置变量。
pub fn builtin_variable(name: &str) -> Option<&'static BuiltinVariable> {
    BUILTIN_VARIABLES
        .iter()
        .find(|variable| variable.name == name)
}

/// 自定义变量命名空间前缀。
pub const CUSTOM_PREFIX: &str = "custom.";

/// 自定义变量键规则：小写字母开头，仅小写字母 / 数字 / 下划线。
pub fn valid_custom_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

/// 提示词主表记录。
#[derive(Debug, Clone)]
pub struct Prompt {
    /// 主键
    pub id: i64,
    /// 稳定标识，创建后不可修改
    pub code: String,
    /// 展示名称
    pub name: String,
    /// 描述
    pub description: Option<String>,
    /// 系统提示词正文
    pub system_content: String,
    /// 用户提示词正文
    pub user_content: String,
    /// 自定义静态变量
    pub custom_variables: BTreeMap<String, String>,
    /// 绑定岗位；为空表示全局提示词
    pub post_id: Option<i64>,
    /// 工具白名单；None 表示不限制，Some([]) 表示无工具
    pub tool_whitelist: Option<Vec<String>>,
    /// 最终回复的 JSON Schema；None 表示不校验
    pub output_schema: Option<Value>,
    /// 工具暴露策略
    pub tool_mode: ToolMode,
    /// 灰度目标版本号；为空表示没有进行中的灰度
    pub release_version_no: Option<i32>,
    /// 灰度对照组版本号；与目标版本一起生效
    pub release_baseline_version_no: Option<i32>,
    /// 灰度比例（1–99，命中目标版本的百分比）
    pub release_percent: i16,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 是否默认提示词
    pub is_default: bool,
    /// 当前版本号
    pub version_no: i32,
    /// 创建人
    pub created_by: Option<i64>,
    /// 最近修改人
    pub updated_by: Option<i64>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 灰度比例下限与上限：0 表示直接停止，100 表示无需灰度。
pub const RELEASE_PERCENT_MIN: i16 = 1;
/// 灰度比例上限。
pub const RELEASE_PERCENT_MAX: i16 = 99;

impl Prompt {
    /// 进行中的灰度配置：目标版本、对照版本与比例。
    ///
    /// 任一字段缺失或比例越界都视为没有灰度，避免脏数据改变线上流量。
    pub fn active_release(&self) -> Option<(i32, i32, i16)> {
        let target = self.release_version_no?;
        let baseline = self.release_baseline_version_no?;
        if target == baseline
            || !(RELEASE_PERCENT_MIN..=RELEASE_PERCENT_MAX).contains(&self.release_percent)
        {
            return None;
        }
        Some((target, baseline, self.release_percent))
    }
}

/// 按提示词与用户计算稳定灰度分桶：0–99，同一输入恒定。
///
/// 使用 FNV-1a 对两个 id 的固定字节序哈希，重启、扩缩容与多实例结果一致；
/// 不依赖进程内随机种子，避免同一用户在不同节点命中不同版本。
pub fn gray_bucket(prompt_id: i64, user_id: i64) -> u8 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for byte in prompt_id
        .to_le_bytes()
        .iter()
        .chain(user_id.to_le_bytes().iter())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    (hash % 100) as u8
}

/// 提示词写入参数。
#[derive(Debug, Clone)]
pub struct PromptDraft {
    /// 新增时必填；编辑时忽略
    pub code: Option<String>,
    /// 展示名称
    pub name: String,
    /// 描述
    pub description: Option<String>,
    /// 系统提示词正文
    pub system_content: String,
    /// 用户提示词正文
    pub user_content: String,
    /// 自定义静态变量
    pub custom_variables: BTreeMap<String, String>,
    /// 绑定岗位；为空表示全局提示词
    pub post_id: Option<i64>,
    /// 工具白名单；None 表示不限制，Some([]) 表示无工具
    pub tool_whitelist: Option<Vec<String>>,
    /// 最终回复的 JSON Schema；None 表示不校验
    pub output_schema: Option<Value>,
    /// 工具暴露策略
    pub tool_mode: ToolMode,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 列表筛选条件。
#[derive(Debug, Clone, Default)]
pub struct PromptQuery {
    /// 名称 / 编码 / 描述模糊匹配
    pub keyword: Option<String>,
    /// 状态筛选
    pub status: Option<i16>,
}

/// 版本动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAction {
    /// 创建
    Create,
    /// 更新
    Update,
    /// 回滚
    Rollback,
    /// 删除
    Delete,
}

impl PromptAction {
    /// 落库字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
            Self::Rollback => "rollback",
            Self::Delete => "delete",
        }
    }

    /// 解析落库字符串；未知值按 update 处理，避免读取历史失败。
    pub fn parse(value: &str) -> Self {
        match value {
            "create" => Self::Create,
            "rollback" => Self::Rollback,
            "delete" => Self::Delete,
            _ => Self::Update,
        }
    }
}

/// 历史快照：与主表字段一一对应，序列化为 camelCase 存入 JSONB。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSnapshot {
    /// 稳定标识
    pub code: String,
    /// 展示名称
    pub name: String,
    /// 描述
    pub description: Option<String>,
    /// 系统提示词正文
    pub system_content: String,
    /// 用户提示词正文
    pub user_content: String,
    /// 自定义静态变量
    pub custom_variables: BTreeMap<String, String>,
    /// 绑定岗位；为空表示全局提示词
    #[serde(default)]
    pub post_id: Option<i64>,
    /// 工具白名单；旧版本快照缺失时按不限制处理
    #[serde(default)]
    pub tool_whitelist: Option<Vec<String>>,
    /// 最终回复的 JSON Schema；旧版本快照缺失时不校验
    #[serde(default)]
    pub output_schema: Option<Value>,
    /// 工具暴露策略；旧版本快照缺失时按 auto 处理
    #[serde(default)]
    pub tool_mode: ToolMode,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 是否默认
    pub is_default: bool,
    /// 版本号
    pub version_no: i32,
}

impl PromptSnapshot {
    /// 由主表记录生成快照。
    pub fn from_prompt(prompt: &Prompt) -> Self {
        Self {
            code: prompt.code.clone(),
            name: prompt.name.clone(),
            description: prompt.description.clone(),
            system_content: prompt.system_content.clone(),
            user_content: prompt.user_content.clone(),
            custom_variables: prompt.custom_variables.clone(),
            post_id: prompt.post_id,
            tool_whitelist: prompt.tool_whitelist.clone(),
            output_schema: prompt.output_schema.clone(),
            tool_mode: prompt.tool_mode,
            status: prompt.status,
            is_default: prompt.is_default,
            version_no: prompt.version_no,
        }
    }
}

/// 提示词版本历史。
#[derive(Debug, Clone)]
pub struct PromptVersion {
    /// 历史行主键，同时是 run 的版本锚点
    pub id: i64,
    /// 所属提示词
    pub prompt_id: i64,
    /// 版本号
    pub version_no: i32,
    /// 动作
    pub action: PromptAction,
    /// 当时完整快照
    pub snapshot: PromptSnapshot,
    /// 操作人
    pub operator_user_id: Option<i64>,
    /// 备注：回滚时记录目标版本
    pub remark: Option<String>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
}

/// 评测报告：显式评测归档。
#[derive(Debug, Clone)]
pub struct PromptEvalReport {
    /// 主键
    pub id: i64,
    /// 提示词
    pub prompt_id: i64,
    /// 被评测的版本（history.id）
    pub prompt_version_id: i64,
    /// 版本号
    pub version_no: i32,
    /// passed / failed / error
    pub status: String,
    /// 任务总数
    pub total: i32,
    /// 通过数
    pub passed: i32,
    /// 通过率 0-1
    pub pass_rate: f64,
    /// 评测时对比的上一版通过率
    pub baseline_pass_rate: Option<f64>,
    /// 输入 token
    pub input_tokens: i64,
    /// 输出 token
    pub output_tokens: i64,
    /// 成本（微元）
    pub cost_micros: i64,
    /// 提供方
    pub provider: Option<String>,
    /// 模型
    pub model: Option<String>,
    /// 逐任务明细
    pub report: serde_json::Value,
    /// 发起人
    pub created_by: Option<i64>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
}

/// 待写入的评测报告。
#[derive(Debug, Clone)]
pub struct NewPromptEvalReport {
    /// 提示词
    pub prompt_id: i64,
    /// 被评测的版本
    pub prompt_version_id: i64,
    /// 版本号
    pub version_no: i32,
    /// passed / failed / error
    pub status: String,
    /// 任务总数
    pub total: i32,
    /// 通过数
    pub passed: i32,
    /// 通过率
    pub pass_rate: f64,
    /// 基线通过率
    pub baseline_pass_rate: Option<f64>,
    /// 输入 token
    pub input_tokens: i64,
    /// 输出 token
    pub output_tokens: i64,
    /// 成本
    pub cost_micros: i64,
    /// 提供方
    pub provider: Option<String>,
    /// 模型
    pub model: Option<String>,
    /// 明细
    pub report: serde_json::Value,
    /// 发起人
    pub created_by: Option<i64>,
}

/// 提示词仓储：主表、版本历史与评测报告。
#[async_trait]
pub trait PromptRepository: Send + Sync {
    /// 列表（按更新时间倒序）。
    async fn list(&self, query: &PromptQuery) -> anyhow::Result<Vec<Prompt>>;

    /// 按 id 查询。
    async fn find(&self, id: i64) -> anyhow::Result<Option<Prompt>>;

    /// 按编码查询。
    async fn find_by_code(&self, code: &str) -> anyhow::Result<Option<Prompt>>;

    /// 当前启用的全局默认提示词（未绑定岗位）。
    async fn find_default(&self) -> anyhow::Result<Option<Prompt>>;

    /// 指定岗位当前启用的提示词。
    async fn find_for_post(&self, post_id: i64) -> anyhow::Result<Option<Prompt>>;

    /// 创建主表并写入 create 版本，返回新记录。
    async fn create(&self, draft: &PromptDraft, operator: Option<i64>) -> anyhow::Result<Prompt>;

    /// 更新主表并写入 update 版本；`expected_version` 不匹配返回 None。
    async fn update(
        &self,
        id: i64,
        draft: &PromptDraft,
        expected_version: i32,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>>;

    /// 删除主表并写入 delete 快照；历史保留。
    async fn delete(&self, id: i64, operator: Option<i64>) -> anyhow::Result<bool>;

    /// 设为默认：清空其它默认后置位。
    async fn set_default(&self, id: i64, operator: Option<i64>) -> anyhow::Result<Option<Prompt>>;

    /// 启停；停用默认项时同步取消默认，停用同时结束灰度。
    async fn set_status(
        &self,
        id: i64,
        status: i16,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>>;

    /// 设置灰度：目标版本、对照版本与比例；只改控制面状态，不产生新版本。
    async fn set_release(
        &self,
        id: i64,
        target_version_no: i32,
        baseline_version_no: i32,
        percent: i16,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>>;

    /// 结束灰度：清空灰度字段，流量回到主表当前内容。
    async fn clear_release(&self, id: i64, operator: Option<i64>)
    -> anyhow::Result<Option<Prompt>>;

    /// 版本历史（版本号倒序）。
    async fn versions(&self, prompt_id: i64) -> anyhow::Result<Vec<PromptVersion>>;

    /// 按版本主键查询快照；用于 run 恢复。
    async fn find_version(&self, version_id: i64) -> anyhow::Result<Option<PromptVersion>>;

    /// 回滚：把目标版本快照复制为新版本并覆盖主表；任何进行中的灰度随之结束。
    async fn rollback(
        &self,
        id: i64,
        target_version_no: i32,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>>;

    /// 写入评测报告。
    async fn insert_eval(&self, report: &NewPromptEvalReport) -> anyhow::Result<PromptEvalReport>;

    /// 指定提示词的最新评测报告。
    async fn latest_eval(&self, prompt_id: i64) -> anyhow::Result<Option<PromptEvalReport>>;

    /// 指定提示词与版本的最新评测报告。
    async fn latest_eval_for_version(
        &self,
        prompt_id: i64,
        version_no: i32,
    ) -> anyhow::Result<Option<PromptEvalReport>>;

    /// 评测历史（时间倒序）。
    async fn eval_history(&self, prompt_id: i64) -> anyhow::Result<Vec<PromptEvalReport>>;
}

/// 运行时变量值集合。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VariableValues {
    /// 登录账号
    pub user_name: String,
    /// 昵称
    pub nickname: String,
    /// 部门名称
    pub dept_name: String,
    /// 岗位名称
    pub post_name: String,
    /// 当前日期 YYYY-MM-DD（Asia/Shanghai）
    pub today: String,
    /// 当前时间 YYYY-MM-DD HH:mm:ss（Asia/Shanghai）
    pub now: String,
}

impl VariableValues {
    /// 按服务端时间与用户身份构造变量值；用户相关字段缺失时为空串。
    pub fn new(
        user_name: &str,
        nickname: &str,
        dept_name: &str,
        post_name: &str,
        at: DateTime<Utc>,
    ) -> Self {
        // 中国时区无夏令时，固定 +08:00 即可，无需引入时区数据库
        let offset = FixedOffset::east_opt(8 * 3600).expect("东八区偏移合法");
        let local = offset.from_utc_datetime(&at.naive_utc());
        Self {
            user_name: truncate_chars(user_name, VARIABLE_VALUE_MAX_CHARS),
            nickname: truncate_chars(nickname, VARIABLE_VALUE_MAX_CHARS),
            dept_name: truncate_chars(dept_name, VARIABLE_VALUE_MAX_CHARS),
            post_name: truncate_chars(post_name, VARIABLE_VALUE_MAX_CHARS),
            today: local.format("%Y-%m-%d").to_string(),
            now: local.format("%Y-%m-%d %H:%M:%S").to_string(),
        }
    }

    /// 按变量名取值；未知变量返回空串。
    pub fn get(&self, name: &str) -> &str {
        match name {
            "user_name" => &self.user_name,
            "nickname" => &self.nickname,
            "dept_name" => &self.dept_name,
            "post_name" => &self.post_name,
            "today" => &self.today,
            "now" => &self.now,
            _ => "",
        }
    }
}

/// 渲染结果：一次 run 固定使用的提示词版本与文本。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedPrompt {
    /// 版本历史 id；为空表示使用配置兜底
    pub version_id: Option<i64>,
    /// 提示词 id
    pub prompt_id: Option<i64>,
    /// 版本号
    pub version_no: Option<i32>,
    /// 渲染后的系统提示
    pub system: String,
    /// 渲染后的用户提示；空串表示不注入
    pub user: Option<String>,
    /// 绑定岗位；为空表示全局默认或配置兜底
    pub post_id: Option<i64>,
    /// 工具白名单；None 表示不限制
    pub tool_whitelist: Option<Vec<String>>,
    /// 最终回复的 JSON Schema；None 表示不校验
    pub output_schema: Option<Value>,
    /// 工具暴露策略
    pub tool_mode: ToolMode,
}

impl RenderedPrompt {
    /// 配置兜底：没有默认提示词时使用 `[llm].system_prompt`。
    pub fn fallback(system: String) -> Self {
        Self {
            system,
            ..Self::default()
        }
    }
}

/// 解析模板中的变量名：保持出现顺序，去重。
pub fn parse_variables(template: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let name = after[..end].trim();
        if !name.is_empty() && !names.iter().any(|existing| existing == name) {
            names.push(name.to_string());
        }
        rest = &after[end + 2..];
    }
    names
}

/// 校验自定义变量声明：键规则、数量与值长度。
pub fn validate_custom_variables(custom: &BTreeMap<String, String>) -> Result<(), String> {
    if custom.len() > CUSTOM_VARIABLE_MAX {
        return Err(format!(
            "自定义变量最多 {CUSTOM_VARIABLE_MAX} 个，当前 {} 个",
            custom.len()
        ));
    }
    for (key, value) in custom {
        if !valid_custom_key(key) {
            return Err(format!(
                "自定义变量键 {key} 不合法：只能包含小写字母、数字与下划线，且以小写字母开头"
            ));
        }
        if value.chars().count() > VARIABLE_VALUE_MAX_CHARS {
            return Err(format!(
                "自定义变量 {key} 的值长度不能超过 {VARIABLE_VALUE_MAX_CHARS} 个字符"
            ));
        }
    }
    Ok(())
}

/// 校验输出契约：工具策略组合、schema 结构与可编译性。
///
/// 保存期就拒绝不可编译的 schema，避免运行期才发现契约无效；
/// 校验只做静态检查，不调用模型。
pub fn validate_output_contract(
    schema: Option<&Value>,
    tool_mode: ToolMode,
    tool_whitelist: Option<&[String]>,
) -> Result<(), String> {
    if tool_mode == ToolMode::None && tool_whitelist.is_some_and(|entries| !entries.is_empty()) {
        return Err("工具策略为 none 时不能同时配置工具白名单".to_string());
    }
    let Some(schema) = schema else {
        return Ok(());
    };
    if !schema.is_object() {
        return Err("输出 JSON Schema 必须是 JSON 对象".to_string());
    }
    let bytes = serde_json::to_vec(schema)
        .map_err(|error| format!("输出 JSON Schema 序列化失败：{error}"))?
        .len();
    if bytes > OUTPUT_SCHEMA_MAX_BYTES {
        return Err(format!(
            "输出 JSON Schema 不能超过 {OUTPUT_SCHEMA_MAX_BYTES} 字节，当前 {bytes} 字节"
        ));
    }
    jsonschema::validator_for(schema).map_err(|error| format!("输出 JSON Schema 非法：{error}"))?;
    Ok(())
}

/// 校验最终回复是否符合输出契约。
///
/// 容忍一层 ```json 代码围栏；错误摘要会回填给模型做一次纠偏，
/// 因此截断到固定长度，避免把校验明细整段塞进上下文。
pub fn validate_output(schema: &Value, content: &str) -> Result<(), String> {
    let value = parse_json_output(content)?;
    let validator = jsonschema::validator_for(schema)
        .map_err(|error| format!("输出 JSON Schema 非法：{error}"))?;
    let errors: Vec<String> = validator
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    if errors.is_empty() {
        return Ok(());
    }
    let joined = errors.join("；");
    let mut summary: String = joined.chars().take(OUTPUT_ERROR_MAX_CHARS).collect();
    if joined.chars().count() > OUTPUT_ERROR_MAX_CHARS {
        summary.push('…');
    }
    Err(summary)
}

/// 解析模型回复中的 JSON：去掉一层 ```json 围栏与首尾空白。
pub fn parse_json_output(content: &str) -> Result<Value, String> {
    let text = strip_code_fence(content.trim());
    serde_json::from_str(text).map_err(|error| format!("回复不是合法 JSON：{error}"))
}

/// 去掉一层 Markdown 代码围栏；没有围栏时原样返回。
fn strip_code_fence(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("```") else {
        return text;
    };
    // 跳过语言标记（如 json）所在行
    let rest = match rest.find('\n') {
        Some(index) => &rest[index + 1..],
        None => return text,
    };
    let trimmed = rest.trim_end();
    trimmed.strip_suffix("```").unwrap_or(trimmed).trim()
}

/// 校验单段提示词：长度、变量存在性与系统提示禁用规则。
pub fn validate_content(
    section: PromptSection,
    content: &str,
    custom: &BTreeMap<String, String>,
) -> Result<(), String> {
    let chars = content.chars().count();
    if chars > section.max_chars() {
        return Err(format!(
            "{}长度不能超过 {} 个字符，当前 {chars} 个",
            section.label(),
            section.max_chars()
        ));
    }
    for name in parse_variables(content) {
        if let Some(builtin) = builtin_variable(&name) {
            if section == PromptSection::System && !builtin.system_allowed {
                return Err(format!(
                    "{}不得引用 {{{{{name}}}}}：{}",
                    section.label(),
                    builtin.description
                ));
            }
            continue;
        }
        if let Some(key) = name.strip_prefix(CUSTOM_PREFIX) {
            if key.is_empty() {
                return Err("自定义变量名为空：{{custom.}}".to_string());
            }
            if !custom.contains_key(key) {
                return Err(format!(
                    "{}引用了未声明的自定义变量 {{{{{name}}}}}",
                    section.label()
                ));
            }
            continue;
        }
        return Err(format!("{}引用了未知变量 {{{{{name}}}}}", section.label()));
    }
    Ok(())
}

/// 渲染模板：单次非递归替换，未知变量保留原样（保存期已校验）。
pub fn render(
    template: &str,
    values: &VariableValues,
    custom: &BTreeMap<String, String>,
) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            output.push_str(&rest[start..]);
            return output;
        };
        let raw = &after[..end];
        let name = raw.trim();
        if let Some(key) = name.strip_prefix(CUSTOM_PREFIX) {
            if let Some(value) = custom.get(key) {
                output.push_str(value);
            } else {
                output.push_str(&after[..end + 2]);
            }
        } else if builtin_variable(name).is_some() {
            output.push_str(values.get(name));
        } else {
            output.push_str(&after[..end + 2]);
        }
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    output
}

/// 渲染一条提示词的 system 与 user；空正文返回 None。
pub fn render_prompt(
    system_content: &str,
    user_content: &str,
    custom: &BTreeMap<String, String>,
    values: &VariableValues,
) -> (String, Option<String>) {
    let system = render(system_content, values, custom).trim().to_string();
    let user = render(user_content, values, custom).trim().to_string();
    (system, (!user.is_empty()).then_some(user))
}

/// 截断到指定字符数。
fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    value.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn values() -> VariableValues {
        VariableValues::new(
            "admin",
            "管理员",
            "研发部",
            "后端工程师",
            Utc.with_ymd_and_hms(2026, 11, 29, 7, 4, 5).unwrap(),
        )
    }

    fn prompt_with_release(target: Option<i32>, baseline: Option<i32>, percent: i16) -> Prompt {
        Prompt {
            id: 7,
            code: "assistant".to_string(),
            name: "助手".to_string(),
            description: None,
            system_content: "你是助手".to_string(),
            user_content: String::new(),
            custom_variables: BTreeMap::new(),
            post_id: None,
            tool_whitelist: None,
            output_schema: None,
            tool_mode: ToolMode::Auto,
            release_version_no: target,
            release_baseline_version_no: baseline,
            release_percent: percent,
            status: 1,
            is_default: true,
            version_no: 2,
            created_by: None,
            updated_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn gray_bucket_is_stable_and_bounded() {
        let first = gray_bucket(7, 42);
        assert_eq!(first, gray_bucket(7, 42), "同一输入必须命中同一分桶");
        assert!(first < 100, "分桶范围必须是 0–99");
        assert_ne!(
            gray_bucket(7, 42),
            gray_bucket(8, 42),
            "不同提示词应按各自维度分桶"
        );

        // 分桶应覆盖多个取值，避免恒定为 0 导致灰度失效
        let buckets: std::collections::BTreeSet<u8> =
            (1..=64).map(|user_id| gray_bucket(7, user_id)).collect();
        assert!(buckets.len() > 8, "分桶分布过于集中：{buckets:?}");
    }

    #[test]
    fn active_release_requires_complete_valid_fields() {
        assert_eq!(
            prompt_with_release(Some(2), Some(1), 20).active_release(),
            Some((2, 1, 20))
        );
        assert_eq!(
            prompt_with_release(None, Some(1), 20).active_release(),
            None,
            "缺少目标版本视为未启用灰度"
        );
        assert_eq!(
            prompt_with_release(Some(2), None, 20).active_release(),
            None,
            "缺少对照版本视为未启用灰度"
        );
        assert_eq!(
            prompt_with_release(Some(2), Some(1), 0).active_release(),
            None,
            "比例 0 应走停止接口而不是灰度"
        );
        assert_eq!(
            prompt_with_release(Some(2), Some(1), 100).active_release(),
            None,
            "比例 100 应走转正而不是灰度"
        );
        assert_eq!(
            prompt_with_release(Some(2), Some(2), 20).active_release(),
            None,
            "目标与对照相同时灰度没有意义"
        );
    }

    #[test]
    fn parses_variables_and_ignores_whitespace_and_duplicates() {
        assert!(parse_variables("没有变量").is_empty());
        assert_eq!(
            parse_variables("{{ user_name }} 与 {{dept_name}} 和 {{user_name}}"),
            vec!["user_name", "dept_name"]
        );
        assert_eq!(
            parse_variables("{{custom.product_name}}"),
            vec!["custom.product_name"]
        );
        assert!(parse_variables("{{未闭合").is_empty());
        assert!(parse_variables("{{   }}").is_empty());
    }

    #[test]
    fn validates_known_variables_and_rejects_unknown() {
        let customs = custom(&[("product_name", "LingoMesh")]);
        assert!(
            validate_content(
                PromptSection::System,
                "你是 {{user_name}} 的助手，产品 {{custom.product_name}}",
                &customs
            )
            .is_ok()
        );
        let error =
            validate_content(PromptSection::User, "你好 {{unknown}}", &customs).unwrap_err();
        assert!(error.contains("unknown"), "{error}");
        let error =
            validate_content(PromptSection::User, "{{custom.missing}}", &customs).unwrap_err();
        assert!(error.contains("custom.missing"), "{error}");
    }

    #[test]
    fn system_prompt_rejects_nickname_and_now() {
        let customs = BTreeMap::new();
        for name in ["nickname", "now"] {
            let content = format!("{{{{{name}}}}}");
            let error = validate_content(PromptSection::System, &content, &customs).unwrap_err();
            assert!(error.contains(name), "{error}");
            assert!(
                validate_content(PromptSection::User, &content, &customs).is_ok(),
                "{name} 允许用于用户提示"
            );
        }
    }

    #[test]
    fn enforces_length_and_custom_variable_limits() {
        let customs = BTreeMap::new();
        let system = "字".repeat(SYSTEM_MAX_CHARS + 1);
        assert!(validate_content(PromptSection::System, &system, &customs).is_err());
        let user = "字".repeat(USER_MAX_CHARS + 1);
        assert!(validate_content(PromptSection::User, &user, &customs).is_err());

        let mut too_many = BTreeMap::new();
        for index in 0..=CUSTOM_VARIABLE_MAX {
            too_many.insert(format!("key_{index}"), "值".to_string());
        }
        assert!(validate_custom_variables(&too_many).is_err());

        let mut bad_key = BTreeMap::new();
        bad_key.insert("Bad-Key".to_string(), "值".to_string());
        assert!(validate_custom_variables(&bad_key).is_err());

        let mut long_value = BTreeMap::new();
        long_value.insert(
            "long".to_string(),
            "值".repeat(VARIABLE_VALUE_MAX_CHARS + 1),
        );
        assert!(validate_custom_variables(&long_value).is_err());
    }

    #[test]
    fn renders_once_without_recursion() {
        let customs = custom(&[("product_name", "LingoMesh"), ("nested", "{{user_name}}")]);
        let rendered = render(
            "{{user_name}}/{{dept_name}}/{{post_name}}/{{today}}/{{now}}/{{custom.product_name}}/{{custom.nested}}",
            &values(),
            &customs,
        );
        assert_eq!(
            rendered,
            "admin/研发部/后端工程师/2026-11-29/2026-11-29 15:04:05/LingoMesh/{{user_name}}",
            "变量值中的花括号不得再次展开"
        );
    }

    #[test]
    fn renders_chinese_date_in_east_eight() {
        let values = VariableValues::new(
            "",
            "",
            "",
            "",
            Utc.with_ymd_and_hms(2026, 11, 29, 16, 0, 0).unwrap(),
        );
        assert_eq!(values.today, "2026-11-30");
    }

    #[test]
    fn empty_system_and_user_render_to_empty() {
        let (system, user) = render_prompt("  ", "  ", &BTreeMap::new(), &values());
        assert!(system.is_empty());
        assert!(user.is_none());
    }

    #[test]
    fn snapshot_roundtrip_keeps_custom_variables() {
        let prompt = Prompt {
            id: 1,
            code: "assistant".to_string(),
            name: "助手".to_string(),
            description: None,
            system_content: "你是助手".to_string(),
            user_content: "{{custom.product_name}}".to_string(),
            custom_variables: custom(&[("product_name", "LingoMesh")]),
            post_id: Some(9),
            tool_whitelist: Some(vec!["user.*".to_string()]),
            output_schema: Some(serde_json::json!({ "type": "object" })),
            tool_mode: ToolMode::None,
            release_version_no: Some(4),
            release_baseline_version_no: Some(3),
            release_percent: 20,
            status: 1,
            is_default: true,
            version_no: 3,
            created_by: None,
            updated_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let snapshot = PromptSnapshot::from_prompt(&prompt);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["systemContent"], "你是助手");
        assert_eq!(json["isDefault"], true);
        assert_eq!(json["versionNo"], 3);

        let restored: PromptSnapshot = serde_json::from_value(json).unwrap();
        assert_eq!(restored.custom_variables["product_name"], "LingoMesh");
        assert_eq!(restored.code, "assistant");
        assert_eq!(restored.status, 1);
        assert_eq!(restored.tool_mode, ToolMode::None);
        assert_eq!(restored.output_schema.unwrap()["type"], "object");
    }

    #[test]
    fn tool_mode_round_trips_and_rejects_unknown() {
        assert_eq!(ToolMode::parse("AUTO"), Some(ToolMode::Auto));
        assert_eq!(ToolMode::parse(" none "), Some(ToolMode::None));
        assert_eq!(ToolMode::parse("required"), None);
        assert_eq!(ToolMode::default(), ToolMode::Auto);
        assert_eq!(
            serde_json::to_value(ToolMode::None).unwrap(),
            serde_json::json!("none")
        );
    }

    #[test]
    fn validates_output_contract_shape_and_compilation() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["answer"],
            "properties": { "answer": { "type": "string" } }
        });
        assert!(validate_output_contract(Some(&schema), ToolMode::Auto, None).is_ok());
        assert!(validate_output_contract(None, ToolMode::None, Some(&[])).is_ok());

        assert!(
            validate_output_contract(None, ToolMode::None, Some(&["user.list".to_string()]))
                .unwrap_err()
                .contains("白名单")
        );
        assert!(
            validate_output_contract(Some(&serde_json::json!([1])), ToolMode::Auto, None)
                .unwrap_err()
                .contains("JSON 对象")
        );
        assert!(
            validate_output_contract(
                Some(
                    &serde_json::json!({ "type": "object", "properties": { "x": { "type": 1 } } })
                ),
                ToolMode::Auto,
                None
            )
            .is_err(),
            "不可编译的 schema 应在保存期被拒绝"
        );
        let oversized =
            serde_json::json!({ "type": "object", "title": "字".repeat(OUTPUT_SCHEMA_MAX_BYTES) });
        assert!(
            validate_output_contract(Some(&oversized), ToolMode::Auto, None)
                .unwrap_err()
                .contains("不能超过")
        );
    }

    #[test]
    fn validates_final_output_and_strips_code_fence() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["answer"],
            "properties": { "answer": { "type": "string" } }
        });
        assert!(validate_output(&schema, "{\"answer\":\"好的\"}").is_ok());
        assert!(
            validate_output(&schema, "```json\n{\"answer\":\"好的\"}\n```").is_ok(),
            "一层 json 代码围栏应被容忍"
        );

        let error = validate_output(&schema, "不是 JSON").unwrap_err();
        assert!(error.contains("JSON"), "{error}");
        let error = validate_output(&schema, "{\"answer\":1}").unwrap_err();
        assert!(
            error.contains("answer") || error.contains("string"),
            "{error}"
        );
        let error = validate_output(&schema, "{}").unwrap_err();
        assert!(!error.is_empty(), "缺少必填字段应返回校验错误");
    }
}
