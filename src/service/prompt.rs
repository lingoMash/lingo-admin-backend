//! 提示词服务：管理端 CRUD、默认切换门禁、预览，以及运行期渲染。
//!
//! 边界：
//! - 管理操作按工具授权判定，运行期渲染不需要终端用户拥有任何 prompt 权限；
//! - 校验与渲染复用 `domain::prompt` 的纯函数，预览与线上一致；
//! - 评测门禁只读取已归档报告，不在切换默认时同步调用模型。

use std::collections::BTreeMap;

use chrono::Utc;

use crate::config::LlmEvalConfig;
use crate::domain::llm::estimate_text_tokens;
use crate::domain::prompt::{
    BUILTIN_VARIABLES, CODE_MAX_CHARS, DESCRIPTION_MAX_CHARS, NAME_MAX_CHARS, PromptAction,
    PromptSection, RELEASE_PERCENT_MAX, RELEASE_PERCENT_MIN, RenderedPrompt, ToolMode,
    VariableValues, gray_bucket, render_prompt, valid_custom_key, validate_content,
    validate_custom_variables, validate_output_contract,
};
use crate::domain::{
    DeptRepository, PostRepository, Prompt, PromptDraft, PromptEvalReport, PromptQuery,
    PromptRepository, PromptVersion, UserRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};

/// 岗位草稿最多返回的候选模板数。
const TEMPLATE_CANDIDATE_LIMIT: usize = 3;

/// 工具白名单条目上限。
const TOOL_WHITELIST_MAX: usize = 64;

/// 单个白名单条目长度上限。
const TOOL_WHITELIST_ENTRY_MAX_CHARS: usize = 64;

/// 管理端服务依赖。
pub struct PromptService<'a> {
    prompts: &'a dyn PromptRepository,
    tools: &'a dyn crate::domain::ToolRepository,
    users: &'a dyn UserRepository,
    depts: &'a dyn DeptRepository,
    posts: &'a dyn PostRepository,
    eval: LlmEvalConfig,
}

impl<'a> PromptService<'a> {
    /// 绑定仓储与评测门禁配置。
    pub fn new(
        prompts: &'a dyn PromptRepository,
        tools: &'a dyn crate::domain::ToolRepository,
        users: &'a dyn UserRepository,
        depts: &'a dyn DeptRepository,
        posts: &'a dyn PostRepository,
        eval: LlmEvalConfig,
    ) -> Self {
        Self {
            prompts,
            tools,
            users,
            depts,
            posts,
            eval,
        }
    }

    /// 列表。
    pub async fn list(
        &self,
        caller: &CallerContext,
        query: &PromptQuery,
    ) -> Result<Vec<Prompt>, AppError> {
        ensure_tool(caller, self.tools, "prompt.list").await?;
        Ok(self.prompts.list(query).await?)
    }

    /// 详情。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.get").await?;
        self.prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))
    }

    /// 新增：生成 v1 与 create 历史。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &PromptDraft,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.create").await?;
        let draft = normalize(draft, true)?;
        self.validate_post_and_whitelist(&draft).await?;
        self.ensure_post_slot(draft.post_id, draft.status, None)
            .await?;
        let code = draft
            .code
            .clone()
            .ok_or_else(|| AppError::bad_request("prompt.code_required", "提示词编码不能为空"))?;
        if self.prompts.find_by_code(&code).await?.is_some() {
            return Err(AppError::bad_request(
                "prompt.code_exists",
                "提示词编码已存在",
            ));
        }
        Ok(self.prompts.create(&draft, Some(caller.user_id)).await?)
    }

    /// 由岗位说明生成提示词草稿：只返回候选与草稿，不落库。
    pub async fn generate(
        &self,
        caller: &CallerContext,
        post_id: i64,
        template_code: Option<&str>,
    ) -> Result<GenerateOutcome, AppError> {
        ensure_tool(caller, self.tools, "prompt.create").await?;
        let post = self
            .posts
            .find(post_id)
            .await?
            .ok_or_else(|| AppError::not_found("post.not_found", "岗位不存在"))?;
        let candidates = crate::service::agent_template::candidates(
            &post.name,
            &post.description,
            TEMPLATE_CANDIDATE_LIMIT,
        );
        let selected = match template_code.map(str::trim).filter(|code| !code.is_empty()) {
            Some(code) => Some(
                candidates
                    .iter()
                    .find(|candidate| candidate.template.code == code)
                    .cloned()
                    .ok_or_else(|| {
                        AppError::bad_request(
                            "prompt.template_mismatch",
                            "模板不存在或与岗位不匹配",
                        )
                    })?,
            ),
            None => candidates.first().cloned(),
        };
        let draft = crate::service::agent_template::compose_draft(&post, selected.as_ref());
        Ok(GenerateOutcome {
            post,
            candidates,
            draft,
        })
    }

    /// 岗位存在性与白名单工具存在性校验。
    async fn validate_post_and_whitelist(&self, draft: &PromptDraft) -> Result<(), AppError> {
        if let Some(post_id) = draft.post_id
            && self.posts.find(post_id).await?.is_none()
        {
            return Err(AppError::bad_request(
                "prompt.post_missing",
                "绑定岗位不存在",
            ));
        }
        let Some(entries) = draft.tool_whitelist.as_deref() else {
            return Ok(());
        };
        if entries.is_empty() {
            return Ok(());
        }
        let registered = self.tools.list_registered().await?;
        for entry in entries {
            let exists = match entry.strip_suffix(".*") {
                Some(group) => {
                    let prefix = format!("{group}.");
                    registered.iter().any(|tool| tool.name.starts_with(&prefix))
                }
                None => registered.iter().any(|tool| tool.name == *entry),
            };
            if !exists {
                return Err(AppError::bad_request(
                    "common.invalid_param",
                    format!("工具白名单条目 {entry} 不存在"),
                ));
            }
        }
        Ok(())
    }

    /// 一个岗位同时只允许一条启用中的提示词。
    async fn ensure_post_slot(
        &self,
        post_id: Option<i64>,
        status: i16,
        exclude_id: Option<i64>,
    ) -> Result<(), AppError> {
        let (Some(post_id), 1) = (post_id, status) else {
            return Ok(());
        };
        if let Some(existing) = self.prompts.find_for_post(post_id).await?
            && Some(existing.id) != exclude_id
        {
            return Err(AppError::conflict(
                "common.conflict",
                format!("该岗位已绑定启用中的提示词「{}」", existing.name),
            ));
        }
        Ok(())
    }

    /// 回滚目标快照能否落回主表：岗位仍存在且槽位未被其它启用项占用。
    ///
    /// 快照里的岗位绑定会随回滚恢复；若数据库唯一索引才发现冲突，
    /// 会被兜底成「服务内部错误」，因此在写库前先给出明确的冲突提示。
    async fn ensure_rollback_target(
        &self,
        prompt_id: i64,
        target_version_no: i32,
    ) -> Result<(), AppError> {
        let target = self
            .prompts
            .versions(prompt_id)
            .await?
            .into_iter()
            .find(|version| version.version_no == target_version_no)
            .ok_or_else(|| {
                AppError::not_found("prompt.target_version_missing", "提示词或目标版本不存在")
            })?;
        let Some(post_id) = target.snapshot.post_id else {
            return Ok(());
        };
        if self.posts.find(post_id).await?.is_none() {
            return Err(AppError::bad_request(
                "prompt.post_missing",
                "目标版本绑定的岗位不存在",
            ));
        }
        self.ensure_post_slot(Some(post_id), target.snapshot.status, Some(prompt_id))
            .await
    }

    /// 编辑：带版本号乐观锁，生成新版本。
    ///
    /// 岗位绑定与工具白名单采用补丁语义：请求未携带时保留原值，
    /// 避免旧版前端编辑正文时误清岗位绑定。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        version_no: i32,
        patch: PromptPatch,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.update").await?;
        let existing = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        let mut draft = patch.draft;
        draft.post_id = patch.post_id.unwrap_or(existing.post_id);
        draft.tool_whitelist = patch
            .tool_whitelist
            .unwrap_or_else(|| existing.tool_whitelist.clone());
        draft.output_schema = patch
            .output_schema
            .unwrap_or_else(|| existing.output_schema.clone());
        draft.tool_mode = patch.tool_mode.unwrap_or(existing.tool_mode);
        let draft = normalize(&draft, false)?;
        // 全局默认与岗位绑定互斥：默认项一旦绑定岗位，find_default 将不再返回它
        if existing.is_default && draft.post_id.is_some() && draft.status == 1 {
            return Err(AppError::bad_request(
                "prompt.global_default_bind_forbidden",
                "全局默认提示词不能绑定岗位，请先取消默认",
            ));
        }
        self.validate_post_and_whitelist(&draft).await?;
        self.ensure_post_slot(draft.post_id, draft.status, Some(id))
            .await?;
        self.prompts
            .update(id, &draft, version_no, Some(caller.user_id))
            .await?
            .ok_or_else(|| {
                AppError::conflict(
                    "prompt.version_conflict",
                    "提示词已被其他管理员修改，请刷新后重试",
                )
            })
    }

    /// 删除主表并保留历史。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "prompt.delete").await?;
        if self.prompts.find(id).await?.is_none() {
            return Err(AppError::not_found("prompt.not_found", "提示词不存在"));
        }
        if !self.prompts.delete(id, Some(caller.user_id)).await? {
            return Err(AppError::not_found("prompt.not_found", "提示词不存在"));
        }
        Ok(())
    }

    /// 设为默认：先过评测门禁，再清空其它默认。
    pub async fn set_default(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<DefaultOutcome, AppError> {
        ensure_tool(caller, self.tools, "prompt.default").await?;
        let prompt = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        if prompt.status != 1 {
            return Err(AppError::bad_request(
                "prompt.disabled_no_default",
                "停用的提示词不能设为默认",
            ));
        }
        if prompt.post_id.is_some() {
            return Err(AppError::bad_request(
                "prompt.post_no_default",
                "岗位提示词不能设为全局默认，请直接启用该提示词",
            ));
        }
        let warnings = self.check_gate(&prompt).await?;
        let prompt = self
            .prompts
            .set_default(id, Some(caller.user_id))
            .await?
            .ok_or_else(|| {
                AppError::not_found("prompt.not_found_or_disabled", "提示词不存在或已停用")
            })?;
        Ok(DefaultOutcome { prompt, warnings })
    }

    /// 启停：停用默认项时同步取消默认。
    pub async fn set_status(
        &self,
        caller: &CallerContext,
        id: i64,
        status: i16,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.status").await?;
        if status != 0 && status != 1 {
            return Err(AppError::bad_request(
                "user.status_invalid",
                "状态只能为 0 或 1",
            ));
        }
        let prompt = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        if status == 1 {
            self.ensure_post_slot(prompt.post_id, status, Some(id))
                .await?;
        }
        self.prompts
            .set_status(id, status, Some(caller.user_id))
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))
    }

    /// 版本历史：主表删除后仍可查询，供运行锚点追溯。
    pub async fn versions(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<Vec<PromptVersion>, AppError> {
        ensure_tool(caller, self.tools, "prompt.get").await?;
        Ok(self.prompts.versions(id).await?)
    }

    /// 回滚：复制目标版本为新版本。
    pub async fn rollback(
        &self,
        caller: &CallerContext,
        id: i64,
        target_version_no: i32,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.rollback").await?;
        if target_version_no <= 0 {
            return Err(AppError::bad_request(
                "prompt.rollback_target_invalid",
                "回滚目标版本号不合法",
            ));
        }
        self.ensure_rollback_target(id, target_version_no).await?;
        self.prompts
            .rollback(id, target_version_no, Some(caller.user_id))
            .await?
            .ok_or_else(|| {
                AppError::not_found("prompt.target_version_missing", "提示词或目标版本不存在")
            })
    }

    /// 开启或调整灰度：按比例把部分用户切到目标版本，其余留在对照版本。
    ///
    /// 只改控制面状态，不产生新版本；进行中可重复调用以调整比例或版本。
    pub async fn start_release(
        &self,
        caller: &CallerContext,
        id: i64,
        version_no: i32,
        baseline_version_no: Option<i32>,
        percent: i16,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.release").await?;
        if !(RELEASE_PERCENT_MIN..=RELEASE_PERCENT_MAX).contains(&percent) {
            return Err(AppError::bad_request(
                "prompt.release_percent_invalid",
                format!("灰度比例必须在 {RELEASE_PERCENT_MIN}–{RELEASE_PERCENT_MAX} 之间"),
            ));
        }
        let prompt = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        if prompt.status != 1 {
            return Err(AppError::bad_request(
                "prompt.disabled_no_release",
                "停用的提示词不能灰度",
            ));
        }
        if !prompt.is_default && prompt.post_id.is_none() {
            return Err(AppError::bad_request(
                "prompt.release_inactive",
                "只有默认或岗位提示词会参与运行期解析，无法灰度",
            ));
        }
        // 删除快照没有可运行内容，不参与灰度
        let versions: Vec<PromptVersion> = self
            .prompts
            .versions(id)
            .await?
            .into_iter()
            .filter(|version| version.action != PromptAction::Delete)
            .collect();
        if !versions
            .iter()
            .any(|version| version.version_no == version_no)
        {
            return Err(AppError::bad_request(
                "prompt.release_version_missing",
                "灰度目标版本不存在",
            ));
        }
        let baseline_version_no = match baseline_version_no {
            Some(value) => {
                if !versions.iter().any(|version| version.version_no == value) {
                    return Err(AppError::bad_request(
                        "prompt.release_baseline_missing",
                        "灰度对照版本不存在",
                    ));
                }
                value
            }
            // 缺省对照上一版：取小于目标版本的最大版本号
            None => versions
                .iter()
                .map(|version| version.version_no)
                .filter(|value| *value < version_no)
                .max()
                .ok_or_else(|| {
                    AppError::bad_request(
                        "prompt.release_baseline_missing",
                        "灰度目标版本没有可对照的历史版本，请显式指定对照版本",
                    )
                })?,
        };
        if baseline_version_no == version_no {
            return Err(AppError::bad_request(
                "prompt.release_same_version",
                "灰度目标版本不能与对照版本相同",
            ));
        }
        self.prompts
            .set_release(
                id,
                version_no,
                baseline_version_no,
                percent,
                Some(caller.user_id),
            )
            .await?
            .ok_or_else(|| {
                AppError::not_found("prompt.not_found_or_disabled", "提示词不存在或已停用")
            })
    }

    /// 停止灰度：清空控制面状态，流量回到主表当前内容。
    pub async fn stop_release(&self, caller: &CallerContext, id: i64) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.release").await?;
        self.prompts
            .clear_release(id, Some(caller.user_id))
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))
    }

    /// 灰度转正：把目标版本复制为新版本并结束灰度。
    pub async fn promote_release(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.release").await?;
        let prompt = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        let (target, _, _) = prompt
            .active_release()
            .ok_or_else(|| AppError::bad_request("prompt.release_missing", "没有进行中的灰度"))?;
        self.ensure_rollback_target(id, target).await?;
        self.prompts
            .rollback(id, target, Some(caller.user_id))
            .await?
            .ok_or_else(|| {
                AppError::not_found("prompt.target_version_missing", "提示词或目标版本不存在")
            })
    }

    /// 一键回滚：恢复对照版本并结束灰度。
    pub async fn rollback_release(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<Prompt, AppError> {
        ensure_tool(caller, self.tools, "prompt.release").await?;
        let prompt = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        let (_, baseline, _) = prompt
            .active_release()
            .ok_or_else(|| AppError::bad_request("prompt.release_missing", "没有进行中的灰度"))?;
        self.ensure_rollback_target(id, baseline).await?;
        self.prompts
            .rollback(id, baseline, Some(caller.user_id))
            .await?
            .ok_or_else(|| {
                AppError::not_found("prompt.baseline_version_missing", "提示词或对照版本不存在")
            })
    }

    /// 预览：用调用者身份渲染并估算 token。
    pub async fn preview(
        &self,
        caller: &CallerContext,
        draft: &PromptDraft,
    ) -> Result<PreviewOutcome, AppError> {
        ensure_tool(caller, self.tools, "prompt.preview").await?;
        // 预览只关心正文与变量：编码 / 名称未填完不应阻断
        let mut draft = draft.clone();
        draft.code = None;
        if draft.name.trim().is_empty() {
            draft.name = "预览".to_string();
        }
        let normalized = normalize(&draft, false)?;
        let values = self.variable_values(caller.user_id).await;
        let (system, user) = render_prompt(
            &normalized.system_content,
            &normalized.user_content,
            &normalized.custom_variables,
            &values,
        );
        let variables = self
            .variable_entries(&normalized.custom_variables, &values)
            .await;
        Ok(PreviewOutcome {
            system_tokens: estimate_text_tokens(&system),
            user_tokens: user.as_deref().map(estimate_text_tokens).unwrap_or(0),
            system,
            user,
            variables,
            output_schema: normalized.output_schema.clone(),
            tool_mode: normalized.tool_mode,
        })
    }

    /// 内置变量元数据：含示例值与是否允许用于系统提示。
    pub async fn variables(
        &self,
        caller: &CallerContext,
    ) -> Result<&'static [crate::domain::prompt::BuiltinVariable], AppError> {
        ensure_tool(caller, self.tools, "prompt.get").await?;
        Ok(BUILTIN_VARIABLES)
    }

    /// 评测授权：由接口层在调用模型前显式校验。
    pub async fn ensure_eval(&self, caller: &CallerContext) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "prompt.eval").await
    }

    /// 评测历史。
    pub async fn eval_history(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<Vec<PromptEvalReport>, AppError> {
        ensure_tool(caller, self.tools, "prompt.get").await?;
        Ok(self.prompts.eval_history(id).await?)
    }

    /// 解析提示词当前版本的快照，供评测渲染。
    pub async fn render_current(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<(Prompt, PromptVersion, RenderedPrompt), AppError> {
        let prompt = self
            .prompts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("prompt.not_found", "提示词不存在"))?;
        let version = self
            .prompts
            .versions(id)
            .await?
            .into_iter()
            .find(|version| version.version_no == prompt.version_no)
            .ok_or_else(|| AppError::Internal(anyhow::anyhow!("提示词当前版本缺少历史快照")))?;
        let values = self.variable_values(caller.user_id).await;
        let (system, user) = render_prompt(
            &prompt.system_content,
            &prompt.user_content,
            &prompt.custom_variables,
            &values,
        );
        let rendered = RenderedPrompt {
            version_id: Some(version.id),
            prompt_id: Some(prompt.id),
            version_no: Some(prompt.version_no),
            system,
            user,
            post_id: prompt.post_id,
            tool_whitelist: prompt.tool_whitelist.clone(),
            output_schema: prompt.output_schema.clone(),
            tool_mode: prompt.tool_mode,
        };
        Ok((prompt, version, rendered))
    }

    /// 归档评测报告；`run` 由调用方执行后传入结果。
    pub async fn save_eval(
        &self,
        caller: &CallerContext,
        prompt: &Prompt,
        version: &PromptVersion,
        report: &crate::service::llm::eval::EvalReport,
    ) -> Result<PromptEvalReport, AppError> {
        // 对比上一版本的最近一次报告；没有基线时留空
        let baseline = if version.version_no > 1 {
            self.prompts
                .latest_eval_for_version(prompt.id, version.version_no - 1)
                .await?
                .map(|report| report.pass_rate)
        } else {
            None
        };
        let status = if report.total > 0 && report.passed == report.total {
            "passed"
        } else {
            "failed"
        };
        let report_json = serde_json::to_value(report)
            .map_err(|error| AppError::Internal(anyhow::Error::new(error)))?;
        Ok(self
            .prompts
            .insert_eval(&crate::domain::NewPromptEvalReport {
                prompt_id: prompt.id,
                prompt_version_id: version.id,
                version_no: version.version_no,
                status: status.to_string(),
                total: i32::try_from(report.total).unwrap_or(i32::MAX),
                passed: i32::try_from(report.passed).unwrap_or(i32::MAX),
                pass_rate: report.pass_rate,
                baseline_pass_rate: baseline,
                input_tokens: report.input_tokens,
                output_tokens: report.output_tokens,
                cost_micros: report.cost_micros,
                provider: Some(report.provider.clone()),
                model: Some(report.model.clone()),
                report: report_json,
                created_by: Some(caller.user_id),
            })
            .await?)
    }

    /// 评测门禁：off 放行；warn 返回告警；block 直接拒绝。
    async fn check_gate(&self, prompt: &Prompt) -> Result<Vec<String>, AppError> {
        if self.eval.is_off() {
            return Ok(Vec::new());
        }
        let latest = self
            .prompts
            .latest_eval(prompt.id)
            .await?
            .filter(|report| report.version_no == prompt.version_no);
        let Some(latest) = latest else {
            let message = "当前版本尚未完成评测".to_string();
            return self.gate_result(message);
        };
        let mut failures = Vec::new();
        if latest.status == "error" {
            failures.push("最近一次评测执行失败".to_string());
        }
        if latest.pass_rate < self.eval.min_pass_rate {
            failures.push(format!(
                "评测通过率 {:.1}% 低于门禁 {:.1}%",
                latest.pass_rate * 100.0,
                self.eval.min_pass_rate * 100.0
            ));
        }
        if let Some(baseline) = latest.baseline_pass_rate
            && baseline - latest.pass_rate > self.eval.max_regression
        {
            failures.push(format!(
                "评测通过率较上一版下降 {:.1} 个百分点，超过允许的 {:.1}",
                (baseline - latest.pass_rate) * 100.0,
                self.eval.max_regression * 100.0
            ));
        }
        if failures.is_empty() {
            return Ok(Vec::new());
        }
        self.gate_result(failures.join("；"))
    }

    /// 按门禁模式处理失败原因。
    fn gate_result(&self, message: String) -> Result<Vec<String>, AppError> {
        if self.eval.is_block() {
            Err(AppError::bad_request(
                "common.invalid_param",
                format!(
                    "评测门禁未通过：{message}；如需强制切换请先将 llm.eval.mode 调整为 warn 或 off"
                ),
            ))
        } else {
            tracing::warn!(%message, "提示词评测门禁告警");
            Ok(vec![format!("评测门禁告警：{message}")])
        }
    }

    /// 调用者身份对应的变量值；读取失败按空值降级，不阻断预览。
    async fn variable_values(&self, user_id: i64) -> VariableValues {
        let user = self.users.find_by_id(user_id).await.ok().flatten();
        let Some(user) = user else {
            return VariableValues::new("", "", "", "", Utc::now());
        };
        let dept_name = self
            .depts
            .find(user.dept_id)
            .await
            .ok()
            .flatten()
            .map(|dept| dept.name)
            .unwrap_or_default();
        let post_name = match user.post_id {
            Some(post_id) => self
                .posts
                .find(post_id)
                .await
                .ok()
                .flatten()
                .map(|post| post.name)
                .unwrap_or_default(),
            None => String::new(),
        };
        VariableValues::new(
            &user.user_name,
            user.nickname.as_deref().unwrap_or_default(),
            &dept_name,
            &post_name,
            Utc::now(),
        )
    }

    /// 预览用变量清单：内置变量 + 自定义变量，带渲染后的实际值。
    async fn variable_entries(
        &self,
        custom: &BTreeMap<String, String>,
        values: &VariableValues,
    ) -> Vec<PreviewVariable> {
        let mut entries: Vec<PreviewVariable> = BUILTIN_VARIABLES
            .iter()
            .map(|variable| PreviewVariable {
                name: variable.name.to_string(),
                label: variable.label.to_string(),
                value: values.get(variable.name).to_string(),
                custom: false,
                system_allowed: variable.system_allowed,
            })
            .collect();
        entries.extend(custom.iter().map(|(key, value)| PreviewVariable {
            name: format!("custom.{key}"),
            label: key.clone(),
            value: value.clone(),
            custom: true,
            system_allowed: true,
        }));
        entries
    }
}

/// 运行期提示词解析：默认提示词或指定版本快照。
pub struct PromptRuntime<'a> {
    prompts: &'a dyn PromptRepository,
    users: &'a dyn UserRepository,
    depts: &'a dyn DeptRepository,
    posts: &'a dyn PostRepository,
    /// `[llm].system_prompt` 兜底文本
    fallback_system: String,
}

impl<'a> PromptRuntime<'a> {
    /// 绑定仓储与兜底系统提示。
    pub fn new(
        prompts: &'a dyn PromptRepository,
        users: &'a dyn UserRepository,
        depts: &'a dyn DeptRepository,
        posts: &'a dyn PostRepository,
        fallback_system: &str,
    ) -> Self {
        Self {
            prompts,
            users,
            depts,
            posts,
            fallback_system: fallback_system.to_string(),
        }
    }

    /// 新 run：优先读取调用者岗位的启用提示词，其次全局默认，最后配置兜底。
    pub async fn resolve_for_user(&self, user_id: i64) -> anyhow::Result<RenderedPrompt> {
        let user = self.users.find_by_id(user_id).await.ok().flatten();
        if let Some(post_id) = user.as_ref().and_then(|user| user.post_id)
            && let Some(prompt) = self.prompts.find_for_post(post_id).await?
        {
            let values = self.values_for(user.as_ref()).await;
            return self.render(&prompt, &values, user_id).await;
        }
        self.resolve_default(user_id).await
    }

    /// 新 run：读取全局默认提示词并渲染；没有默认时回退配置。
    pub async fn resolve_default(&self, user_id: i64) -> anyhow::Result<RenderedPrompt> {
        let Some(prompt) = self.prompts.find_default().await? else {
            return Ok(self.fallback());
        };
        let values = self.variable_values(user_id).await;
        self.render(&prompt, &values, user_id).await
    }

    /// 恢复 run：按版本锚点读取同一快照重渲染；缺失时回退配置。
    pub async fn resolve_version(
        &self,
        version_id: i64,
        user_id: i64,
    ) -> anyhow::Result<Option<RenderedPrompt>> {
        let Some(version) = self.prompts.find_version(version_id).await? else {
            return Ok(None);
        };
        let values = self.variable_values(user_id).await;
        let (system, user) = render_prompt(
            &version.snapshot.system_content,
            &version.snapshot.user_content,
            &version.snapshot.custom_variables,
            &values,
        );
        Ok(Some(RenderedPrompt {
            version_id: Some(version.id),
            prompt_id: Some(version.prompt_id),
            version_no: Some(version.version_no),
            system,
            user,
            post_id: version.snapshot.post_id,
            tool_whitelist: version.snapshot.tool_whitelist.clone(),
            output_schema: version.snapshot.output_schema.clone(),
            tool_mode: version.snapshot.tool_mode,
        }))
    }

    /// 配置兜底。
    pub fn fallback(&self) -> RenderedPrompt {
        RenderedPrompt::fallback(self.fallback_system.trim().to_string())
    }

    /// 渲染指定提示词，并固化实际使用版本的锚点。
    ///
    /// 有进行中的灰度时按 `gray_bucket(prompt_id, user_id)` 分桶：
    /// 命中比例内使用目标版本快照，其余使用对照版本快照；
    /// 任一快照缺失都回退主表内容，保证本轮可运行。
    async fn render(
        &self,
        prompt: &crate::domain::Prompt,
        values: &VariableValues,
        user_id: i64,
    ) -> anyhow::Result<RenderedPrompt> {
        let versions = self.prompts.versions(prompt.id).await?;
        let selected_version_no = match prompt.active_release() {
            Some((target, baseline, percent)) => {
                if i16::from(gray_bucket(prompt.id, user_id)) < percent {
                    target
                } else {
                    baseline
                }
            }
            None => prompt.version_no,
        };
        let snapshot = versions
            .iter()
            .find(|version| version.version_no == selected_version_no);

        let (system, user, post_id, tool_whitelist, output_schema, tool_mode) = match snapshot {
            Some(version) => {
                let (system, user) = render_prompt(
                    &version.snapshot.system_content,
                    &version.snapshot.user_content,
                    &version.snapshot.custom_variables,
                    values,
                );
                (
                    system,
                    user,
                    version.snapshot.post_id,
                    version.snapshot.tool_whitelist.clone(),
                    version.snapshot.output_schema.clone(),
                    version.snapshot.tool_mode,
                )
            }
            None => {
                tracing::warn!(
                    prompt_id = prompt.id,
                    version_no = selected_version_no,
                    "提示词缺少版本快照，本轮回退主表内容"
                );
                let (system, user) = render_prompt(
                    &prompt.system_content,
                    &prompt.user_content,
                    &prompt.custom_variables,
                    values,
                );
                (
                    system,
                    user,
                    prompt.post_id,
                    prompt.tool_whitelist.clone(),
                    prompt.output_schema.clone(),
                    prompt.tool_mode,
                )
            }
        };
        Ok(RenderedPrompt {
            version_id: snapshot.map(|version| version.id),
            prompt_id: Some(prompt.id),
            version_no: Some(selected_version_no),
            system,
            user,
            post_id,
            tool_whitelist,
            output_schema,
            tool_mode,
        })
    }

    /// 调用者身份对应的变量值；读取失败按空值降级，并记录 debug 便于排查。
    async fn variable_values(&self, user_id: i64) -> VariableValues {
        let user = self.users.find_by_id(user_id).await.ok().flatten();
        self.values_for(user.as_ref()).await
    }

    /// 已取得用户时的变量值装载。
    async fn values_for(&self, user: Option<&crate::domain::User>) -> VariableValues {
        let Some(user) = user else {
            tracing::debug!("提示词变量缺失用户信息，按空串替换");
            return VariableValues::new("", "", "", "", Utc::now());
        };
        let user_id = user.id;
        let dept_name = match self.depts.find(user.dept_id).await.ok().flatten() {
            Some(dept) => dept.name,
            None => {
                tracing::debug!(
                    user_id,
                    dept_id = user.dept_id,
                    "提示词变量 dept_name 缺失，按空串替换"
                );
                String::new()
            }
        };
        let post_name = match user.post_id {
            Some(post_id) => match self.posts.find(post_id).await.ok().flatten() {
                Some(post) => post.name,
                None => {
                    tracing::debug!(user_id, post_id, "提示词变量 post_name 缺失，按空串替换");
                    String::new()
                }
            },
            None => String::new(),
        };
        VariableValues::new(
            &user.user_name,
            user.nickname.as_deref().unwrap_or_default(),
            &dept_name,
            &post_name,
            Utc::now(),
        )
    }
}

/// 编辑补丁：区分「未携带」「显式清空」「设置新值」。
#[derive(Debug, Clone)]
pub struct PromptPatch {
    /// 其余字段的完整草稿
    pub draft: PromptDraft,
    /// None 保留原值；Some(None) 清空；Some(Some(id)) 绑定岗位
    pub post_id: Option<Option<i64>>,
    /// None 保留原值；Some(None) 不限制；Some(Some(list)) 设置白名单
    pub tool_whitelist: Option<Option<Vec<String>>>,
    /// None 保留原值；Some(None) 清空；Some(Some(schema)) 设置输出 Schema
    pub output_schema: Option<Option<serde_json::Value>>,
    /// None 保留原值；Some(mode) 设置工具策略
    pub tool_mode: Option<ToolMode>,
}

/// 岗位草稿生成结果：候选模板与可编辑草稿。
#[derive(Debug, Clone)]
pub struct GenerateOutcome {
    /// 来源岗位
    pub post: crate::domain::Post,
    /// 匹配到的候选模板
    pub candidates: Vec<crate::service::agent_template::TemplateCandidate>,
    /// 确定性装配出的草稿，未落库
    pub draft: PromptDraft,
}

/// 预览结果。
#[derive(Debug, Clone)]
pub struct PreviewOutcome {
    /// 渲染后的系统提示
    pub system: String,
    /// 渲染后的用户提示
    pub user: Option<String>,
    /// 系统提示估算 token
    pub system_tokens: i64,
    /// 用户提示估算 token
    pub user_tokens: i64,
    /// 变量与实际值
    pub variables: Vec<PreviewVariable>,
    /// 最终回复的 JSON Schema
    pub output_schema: Option<serde_json::Value>,
    /// 工具暴露策略
    pub tool_mode: ToolMode,
}

/// 预览变量条目。
#[derive(Debug, Clone)]
pub struct PreviewVariable {
    /// 变量名（不含花括号）
    pub name: String,
    /// 展示名称
    pub label: String,
    /// 渲染后的实际值
    pub value: String,
    /// 是否自定义变量
    pub custom: bool,
    /// 是否允许用于系统提示
    pub system_allowed: bool,
}

/// 设为默认的结果：提示词与告警。
#[derive(Debug, Clone)]
pub struct DefaultOutcome {
    /// 更新后的提示词
    pub prompt: Prompt,
    /// 门禁告警（warn 模式）
    pub warnings: Vec<String>,
}

/// 归一化并校验写入参数。
fn normalize(draft: &PromptDraft, require_code: bool) -> Result<PromptDraft, AppError> {
    let code = draft
        .code
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if require_code && code.is_none() {
        return Err(AppError::bad_request(
            "prompt.code_required",
            "提示词编码不能为空",
        ));
    }
    if let Some(code) = code.as_deref() {
        if code.chars().count() > CODE_MAX_CHARS {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("提示词编码长度不能超过 {CODE_MAX_CHARS} 个字符"),
            ));
        }
        if !valid_custom_key(code) {
            return Err(AppError::bad_request(
                "prompt.code_invalid",
                "提示词编码只能包含小写字母、数字与下划线，且以小写字母开头",
            ));
        }
    }

    let name = draft.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request(
            "prompt.name_required",
            "提示词名称不能为空",
        ));
    }
    if name.chars().count() > NAME_MAX_CHARS {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("提示词名称长度不能超过 {NAME_MAX_CHARS} 个字符"),
        ));
    }

    let description = draft
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if let Some(description) = description.as_deref()
        && description.chars().count() > DESCRIPTION_MAX_CHARS
    {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("提示词描述长度不能超过 {DESCRIPTION_MAX_CHARS} 个字符"),
        ));
    }

    if draft.status != 0 && draft.status != 1 {
        return Err(AppError::bad_request(
            "user.status_invalid",
            "状态只能为 0 或 1",
        ));
    }

    let custom_variables: BTreeMap<String, String> = draft
        .custom_variables
        .iter()
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .collect();
    validate_custom_variables(&custom_variables)
        .map_err(|message| AppError::bad_request("prompt.invalid_variable", message))?;

    if draft.post_id.is_some_and(|id| id <= 0) {
        return Err(AppError::bad_request(
            "prompt.post_id_invalid",
            "绑定岗位 id 不合法",
        ));
    }
    let tool_whitelist = normalize_tool_whitelist(draft.tool_whitelist.as_deref())?;

    validate_content(
        PromptSection::System,
        &draft.system_content,
        &custom_variables,
    )
    .map_err(|message| AppError::bad_request("prompt.invalid_content", message))?;
    validate_content(PromptSection::User, &draft.user_content, &custom_variables)
        .map_err(|message| AppError::bad_request("prompt.invalid_content", message))?;
    validate_output_contract(
        draft.output_schema.as_ref(),
        draft.tool_mode,
        tool_whitelist.as_deref(),
    )
    .map_err(|message| AppError::bad_request("prompt.invalid_output_contract", message))?;

    Ok(PromptDraft {
        code,
        name: name.to_string(),
        description,
        system_content: draft.system_content.clone(),
        user_content: draft.user_content.clone(),
        custom_variables,
        post_id: draft.post_id,
        tool_whitelist,
        output_schema: draft.output_schema.clone(),
        tool_mode: draft.tool_mode,
        status: draft.status,
    })
}

/// 白名单条目：精确工具名或 `group.*`，去空白、去重、限量。
fn normalize_tool_whitelist(value: Option<&[String]>) -> Result<Option<Vec<String>>, AppError> {
    let Some(entries) = value else {
        return Ok(None);
    };
    if entries.len() > TOOL_WHITELIST_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("工具白名单最多 {TOOL_WHITELIST_MAX} 项"),
        ));
    }
    let mut normalized: Vec<String> = Vec::with_capacity(entries.len());
    for raw in entries {
        let entry = raw.trim();
        if entry.is_empty() {
            return Err(AppError::bad_request(
                "tool.whitelist_empty",
                "工具白名单条目不能为空",
            ));
        }
        if entry.chars().count() > TOOL_WHITELIST_ENTRY_MAX_CHARS {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!(
                    "工具白名单条目 {entry} 长度不能超过 {TOOL_WHITELIST_ENTRY_MAX_CHARS} 个字符"
                ),
            ));
        }
        let valid = match entry.strip_suffix(".*") {
            Some(group) => valid_tool_identifier(group),
            None => {
                let segments: Vec<&str> = entry.split('.').collect();
                segments.len() >= 2
                    && segments
                        .iter()
                        .all(|segment| valid_tool_identifier(segment))
            }
        };
        if !valid {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("工具白名单条目 {entry} 不合法：只能是工具名或 group.*"),
            ));
        }
        if !normalized.iter().any(|existing| existing == entry) {
            normalized.push(entry.to_string());
        }
    }
    Ok(Some(normalized))
}

/// 工具标识段：小写字母开头，仅小写字母、数字与下划线。
fn valid_tool_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> PromptDraft {
        PromptDraft {
            code: Some("assistant".to_string()),
            name: "助手".to_string(),
            description: None,
            system_content: "你是 {{user_name}}".to_string(),
            user_content: "请使用 {{custom.product_name}}".to_string(),
            custom_variables: BTreeMap::from([(
                "product_name".to_string(),
                "LingoMesh".to_string(),
            )]),
            post_id: None,
            tool_whitelist: None,
            output_schema: None,
            tool_mode: ToolMode::Auto,
            status: 1,
        }
    }

    #[test]
    fn validates_output_contract_on_save() {
        let mut draft = draft();
        draft.tool_mode = ToolMode::None;
        draft.tool_whitelist = Some(vec!["user.list".to_string()]);
        assert!(
            normalize(&draft, false).is_err(),
            "none 策略与工具白名单互斥"
        );

        draft.tool_whitelist = None;
        draft.output_schema = Some(serde_json::json!({ "type": "object" }));
        let normalized = normalize(&draft, false).unwrap();
        assert_eq!(normalized.tool_mode, ToolMode::None);
        assert!(normalized.output_schema.is_some());

        draft.output_schema = Some(serde_json::json!("不是对象"));
        assert!(normalize(&draft, false).is_err(), "非对象 schema 应被拒绝");
    }

    #[test]
    fn normalizes_code_name_and_variables() {
        let mut value = draft();
        value.name = "  助手  ".to_string();
        value.code = Some("  assistant  ".to_string());
        value.custom_variables =
            BTreeMap::from([("  product_name  ".to_string(), "  LingoMesh  ".to_string())]);
        let normalized = normalize(&value, true).unwrap();
        assert_eq!(normalized.name, "助手");
        assert_eq!(normalized.code.as_deref(), Some("assistant"));
        assert_eq!(normalized.custom_variables["product_name"], "LingoMesh");
    }

    #[test]
    fn rejects_invalid_code_and_content() {
        let mut value = draft();
        value.code = Some("Bad-Code".to_string());
        assert!(normalize(&value, true).is_err());

        let mut value = draft();
        value.system_content = "{{nickname}}".to_string();
        assert!(normalize(&value, true).is_err());

        let mut value = draft();
        value.user_content = "{{custom.missing}}".to_string();
        assert!(normalize(&value, true).is_err());
    }

    #[test]
    fn requires_code_only_on_create() {
        let mut value = draft();
        value.code = None;
        assert!(normalize(&value, true).is_err());
        assert!(normalize(&value, false).is_ok());
    }

    #[test]
    fn normalizes_post_binding_and_whitelist() {
        let mut value = draft();
        value.post_id = Some(9);
        value.tool_whitelist = Some(vec![
            " user.* ".to_string(),
            "user.list".to_string(),
            "user.*".to_string(),
        ]);
        let normalized = normalize(&value, true).unwrap();
        assert_eq!(normalized.post_id, Some(9));
        assert_eq!(
            normalized.tool_whitelist,
            Some(vec!["user.*".to_string(), "user.list".to_string()]),
            "条目去空白并按首次出现去重"
        );
    }

    #[test]
    fn rejects_invalid_post_binding_and_whitelist() {
        let mut value = draft();
        value.post_id = Some(0);
        assert!(normalize(&value, true).is_err());

        for entry in ["", "User.list", "user.*.x", "*", "user"] {
            let mut value = draft();
            value.tool_whitelist = Some(vec![entry.to_string()]);
            assert!(normalize(&value, true).is_err(), "条目 {entry} 应被拒绝");
        }
    }

    #[test]
    fn accepts_empty_whitelist_as_no_tools() {
        let mut value = draft();
        value.tool_whitelist = Some(Vec::new());
        assert_eq!(
            normalize(&value, true).unwrap().tool_whitelist,
            Some(Vec::new())
        );
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::{PgStore, test_db};

    fn draft(code: &str) -> PromptDraft {
        PromptDraft {
            code: Some(code.to_string()),
            name: "解析测试提示词".to_string(),
            description: None,
            system_content: "你是测试助手".to_string(),
            user_content: String::new(),
            custom_variables: BTreeMap::new(),
            post_id: None,
            tool_whitelist: None,
            output_schema: None,
            tool_mode: ToolMode::Auto,
            status: 1,
        }
    }

    #[tokio::test]
    async fn generates_draft_from_post_description() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let post_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, 0, 1)",
        )
        .bind(post_id)
        .bind(format!("系统管理员{post_id}"))
        .bind("负责账号、角色、部门与操作日志的日常管理，处理工单并保证 SLA。")
        .execute(&pool)
        .await
        .unwrap();

        let caller = CallerContext {
            user_id: 1,
            dept_id: None,
            is_super: true,
            scope: crate::domain::ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let service = PromptService::new(
            &store,
            &store,
            &store,
            &store,
            &store,
            crate::config::LlmEvalConfig::default(),
        );
        let outcome = service.generate(&caller, post_id, None).await.unwrap();
        assert_eq!(outcome.post.id, post_id);
        assert!(!outcome.candidates.is_empty(), "岗位说明应命中模板");
        assert_eq!(outcome.draft.post_id, Some(post_id));
        assert_eq!(outcome.draft.status, 0, "草稿默认停用");
        assert!(outcome.draft.system_content.contains("系统管理员"));
        assert!(
            outcome
                .draft
                .tool_whitelist
                .as_ref()
                .unwrap()
                .contains(&"user.list".to_string()),
            "模板应给出只读工具建议"
        );

        sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(post_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn rejects_binding_default_prompt_to_post() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let _guard = test_db::DEFAULT_PROMPT_LOCK.lock().await;
        sqlx::query("UPDATE sys_prompt SET is_default = false")
            .execute(&pool)
            .await
            .unwrap();

        let post_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, 0, 1)",
        )
        .bind(post_id)
        .bind(format!("默认绑定岗位{post_id}"))
        .bind("测试岗位说明")
        .execute(&pool)
        .await
        .unwrap();

        let code = format!("pg_default_bind_{post_id}");
        let created = PromptRepository::create(&store, &draft(&code), Some(1))
            .await
            .unwrap();
        let default = store
            .set_default(created.id, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(default.is_default);

        let caller = CallerContext {
            user_id: 1,
            dept_id: None,
            is_super: true,
            scope: crate::domain::ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let service = PromptService::new(
            &store,
            &store,
            &store,
            &store,
            &store,
            crate::config::LlmEvalConfig::default(),
        );

        let mut next = draft(&code);
        next.post_id = Some(post_id);
        let patch = PromptPatch {
            draft: next,
            post_id: Some(Some(post_id)),
            tool_whitelist: None,
            output_schema: None,
            tool_mode: None,
        };
        let error = service
            .update(&caller, created.id, default.version_no, patch)
            .await
            .unwrap_err();
        match error {
            AppError::BadRequest(message) => {
                assert!(message.contains("不能绑定岗位"), "错误信息：{message}");
            }
            _ => panic!("期望参数错误"),
        }

        let after = PromptRepository::find(&store, created.id)
            .await
            .unwrap()
            .unwrap();
        assert!(after.is_default, "拒绝后默认状态必须保持");
        assert_eq!(after.post_id, None, "岗位绑定不得落库");

        PromptRepository::delete(&store, created.id, Some(1))
            .await
            .unwrap();
        sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(post_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn resolves_post_prompt_before_global_default_and_keeps_anchor() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let _guard = test_db::DEFAULT_PROMPT_LOCK.lock().await;
        let user_id = test_db::user_with_tools(&pool, &ids, &["user.list"]).await;

        // 清空默认项，避免部分唯一索引冲突
        sqlx::query("UPDATE sys_prompt SET is_default = false")
            .execute(&pool)
            .await
            .unwrap();

        let post_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, 0, 1)",
        )
        .bind(post_id)
        .bind(format!("解析测试岗位{post_id}"))
        .bind("负责账号与权限管理")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE sys_user SET post_id = $1 WHERE id = $2")
            .bind(post_id)
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();

        let mut global = draft(&format!("pg_global_{post_id}"));
        global.status = 1;
        let global = PromptRepository::create(&store, &global, Some(1))
            .await
            .unwrap();
        let global = store
            .set_default(global.id, Some(1))
            .await
            .unwrap()
            .unwrap();

        let mut bound = draft(&format!("pg_bound_{post_id}"));
        bound.post_id = Some(post_id);
        bound.status = 1;
        bound.system_content = "你是岗位测试助手".to_string();
        bound.tool_whitelist = Some(vec!["user.*".to_string()]);
        let bound = PromptRepository::create(&store, &bound, Some(1))
            .await
            .unwrap();

        let runtime = PromptRuntime::new(&store, &store, &store, &store, "配置兜底");
        let rendered = runtime.resolve_for_user(user_id).await.unwrap();
        assert_eq!(rendered.post_id, Some(post_id), "岗位提示词优先");
        assert_eq!(rendered.tool_whitelist, Some(vec!["user.*".to_string()]));
        assert_eq!(rendered.system, "你是岗位测试助手");

        let version_id = rendered.version_id.unwrap();
        let restored = runtime
            .resolve_version(version_id, user_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(restored.post_id, Some(post_id), "恢复时岗位锚点不丢失");
        assert_eq!(restored.tool_whitelist, Some(vec!["user.*".to_string()]));

        // 解除岗位绑定后回退全局默认
        sqlx::query("UPDATE sys_user SET post_id = NULL WHERE id = $1")
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
        let fallback = runtime.resolve_for_user(user_id).await.unwrap();
        assert_eq!(fallback.post_id, None);
        assert_eq!(fallback.prompt_id, Some(global.id));

        PromptRepository::delete(&store, bound.id, Some(1))
            .await
            .unwrap();
        PromptRepository::delete(&store, global.id, Some(1))
            .await
            .unwrap();
        sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(post_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn gray_release_routes_users_by_version_and_can_rollback() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let _guard = test_db::DEFAULT_PROMPT_LOCK.lock().await;
        sqlx::query("UPDATE sys_prompt SET is_default = false")
            .execute(&pool)
            .await
            .unwrap();

        let code = format!("pg_gray_{}", ids.next_id().unwrap());
        let created = PromptRepository::create(&store, &draft(&code), Some(1))
            .await
            .unwrap();
        let default = store
            .set_default(created.id, Some(1))
            .await
            .unwrap()
            .unwrap();
        let mut changed = draft(&code);
        changed.system_content = "你是灰度助手".to_string();
        let current =
            PromptRepository::update(&store, created.id, &changed, default.version_no, Some(1))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(current.version_no, 2);

        let caller = CallerContext {
            user_id: 1,
            dept_id: None,
            is_super: true,
            scope: crate::domain::ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let service = PromptService::new(
            &store,
            &store,
            &store,
            &store,
            &store,
            crate::config::LlmEvalConfig::default(),
        );

        // 非法比例与不存在的版本在保存期被拒绝
        assert!(
            service
                .start_release(&caller, created.id, 2, None, 0)
                .await
                .is_err()
        );
        assert!(
            service
                .start_release(&caller, created.id, 9, None, 20)
                .await
                .is_err()
        );

        // 缺省对照版本取小于目标的最近版本
        let releasing = service
            .start_release(&caller, created.id, 2, None, 50)
            .await
            .unwrap();
        assert_eq!(releasing.active_release(), Some((2, 1, 50)));

        let runtime = PromptRuntime::new(&store, &store, &store, &store, "配置兜底");
        let mut target_user = None;
        let mut baseline_user = None;
        for user_id in 1..=2000 {
            if gray_bucket(created.id, user_id) < 50 {
                target_user.get_or_insert(user_id);
            } else {
                baseline_user.get_or_insert(user_id);
            }
            if target_user.is_some() && baseline_user.is_some() {
                break;
            }
        }
        let target_user = target_user.expect("应能找到命中灰度分桶的用户");
        let baseline_user = baseline_user.expect("应能找到对照组用户");

        let hit = runtime.resolve_default(target_user).await.unwrap();
        assert_eq!(hit.version_no, Some(2), "命中比例应使用目标版本");
        assert_eq!(hit.system, "你是灰度助手");
        let miss = runtime.resolve_default(baseline_user).await.unwrap();
        assert_eq!(miss.version_no, Some(1), "对照组应使用对照版本");
        assert_eq!(miss.system, "你是测试助手");

        // 版本锚点指向实际使用的快照，恢复时不随灰度变化
        let restored = runtime
            .resolve_version(hit.version_id.unwrap(), target_user)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(restored.system, "你是灰度助手");

        // 一键回滚：恢复对照版本并结束灰度
        let rolled = service.rollback_release(&caller, created.id).await.unwrap();
        assert!(rolled.active_release().is_none(), "回滚后灰度必须结束");
        assert_eq!(rolled.system_content, "你是测试助手");
        let after = runtime.resolve_default(target_user).await.unwrap();
        assert_eq!(after.version_no, Some(rolled.version_no));
        assert_eq!(after.system, "你是测试助手");

        PromptRepository::delete(&store, created.id, Some(1))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn rollback_into_occupied_post_slot_returns_conflict() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let post_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, 0, 1)",
        )
        .bind(post_id)
        .bind(format!("回滚冲突岗位{post_id}"))
        .bind("测试岗位说明")
        .execute(&pool)
        .await
        .unwrap();

        // v1：绑定岗位并启用
        let code = format!("pg_rb_post_{post_id}");
        let mut bound = draft(&code);
        bound.post_id = Some(post_id);
        bound.status = 1;
        let created = PromptRepository::create(&store, &bound, Some(1))
            .await
            .unwrap();

        // v2：解除岗位并停用，腾出槽位
        let mut unbound = draft(&code);
        unbound.post_id = None;
        unbound.status = 0;
        PromptRepository::update(&store, created.id, &unbound, 1, Some(1))
            .await
            .unwrap()
            .unwrap();

        // 另一条启用提示词占用同一岗位
        let mut holder = draft(&format!("pg_rb_holder_{post_id}"));
        holder.post_id = Some(post_id);
        holder.status = 1;
        let holder = PromptRepository::create(&store, &holder, Some(1))
            .await
            .unwrap();

        let caller = CallerContext {
            user_id: 1,
            dept_id: None,
            is_super: true,
            scope: crate::domain::ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let service = PromptService::new(
            &store,
            &store,
            &store,
            &store,
            &store,
            crate::config::LlmEvalConfig::default(),
        );
        let error = service
            .rollback(&caller, created.id, 1)
            .await
            .expect_err("岗位槽位被占用时回滚应返回冲突");
        match error {
            AppError::Conflict(message) => {
                assert!(message.contains("该岗位已绑定"), "错误信息：{message}");
            }
            other => panic!("期望冲突错误，实际：{other:?}"),
        }
        let after = PromptRepository::find(&store, created.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(after.version_no, 2, "冲突时不得写入新版本");

        PromptRepository::delete(&store, holder.id, Some(1))
            .await
            .unwrap();
        PromptRepository::delete(&store, created.id, Some(1))
            .await
            .unwrap();
        sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(post_id)
            .execute(&pool)
            .await
            .unwrap();
    }
}
