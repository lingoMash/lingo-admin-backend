use crate::domain::{Post, PostInput, PostRepository, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};

const NAME_MAX: usize = 64;
const DESCRIPTION_MAX: usize = 2000;

/// 岗位写入草稿。
#[derive(Debug, Clone)]
pub struct PostDraft {
    /// 岗位名称，全局唯一
    pub name: String,
    /// 岗位说明，必填
    pub description: String,
    /// 排序值，不能为负
    pub sort: i32,
    /// 状态：1 启用，0 停用
    pub status: i16,
}

/// 岗位领域服务：公共配置，不做数据范围约束，写操作由工具授权决定。
pub struct PostService<'a> {
    posts: &'a dyn PostRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> PostService<'a> {
    /// 绑定岗位与工具仓储。
    pub fn new(posts: &'a dyn PostRepository, tools: &'a dyn ToolRepository) -> Self {
        Self { posts, tools }
    }

    /// 岗位清单：公共数据，需岗位读取工具授权。
    pub async fn list(&self, caller: &CallerContext) -> Result<Vec<Post>, AppError> {
        ensure_tool(caller, self.tools, "post.list").await?;
        Ok(self.posts.list_all().await?)
    }

    /// 按 id 查询岗位详情。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<Post, AppError> {
        ensure_tool(caller, self.tools, "post.get").await?;
        self.posts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("post.not_found", "岗位不存在"))
    }

    /// 新增岗位，名称全局唯一。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &PostDraft,
    ) -> Result<Post, AppError> {
        ensure_tool(caller, self.tools, "post.create").await?;
        let input = normalize(draft)?;
        if self.posts.name_exists(&input.name, None).await? {
            return Err(AppError::bad_request("post.name_exists", "岗位名称已存在"));
        }
        Ok(self.posts.create(&input).await?)
    }

    /// 编辑岗位，名称全局唯一。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &PostDraft,
    ) -> Result<Post, AppError> {
        ensure_tool(caller, self.tools, "post.update").await?;
        let input = normalize(draft)?;
        if self.posts.name_exists(&input.name, Some(id)).await? {
            return Err(AppError::bad_request("post.name_exists", "岗位名称已存在"));
        }
        self.posts
            .update(id, &input)
            .await?
            .ok_or_else(|| AppError::not_found("post.not_found", "岗位不存在"))
    }

    /// 删除岗位，存在未删除用户时拒绝。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "post.delete").await?;
        if self.posts.find(id).await?.is_none() {
            return Err(AppError::not_found("post.not_found", "岗位不存在"));
        }
        if self.posts.count_users(id).await? > 0 {
            return Err(AppError::bad_request(
                "post.has_users",
                "该岗位下仍有用户，请先调整用户岗位",
            ));
        }
        if !self.posts.delete(id).await? {
            if self.posts.count_users(id).await? > 0 {
                return Err(AppError::bad_request(
                    "post.has_users",
                    "该岗位下仍有用户，请先调整用户岗位",
                ));
            }
            return Err(AppError::not_found("post.not_found", "岗位不存在"));
        }
        Ok(())
    }
}

/// 归一化写入参数：岗位名称与岗位说明必填。
fn normalize(draft: &PostDraft) -> Result<PostInput, AppError> {
    let name = draft.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request(
            "post.name_required",
            "岗位名称不能为空",
        ));
    }
    if name.chars().count() > NAME_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("岗位名称长度不能超过 {NAME_MAX} 个字符"),
        ));
    }

    let description = draft.description.trim();
    if description.is_empty() {
        return Err(AppError::bad_request(
            "post.description_required",
            "岗位说明不能为空",
        ));
    }
    if description.chars().count() > DESCRIPTION_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("岗位说明长度不能超过 {DESCRIPTION_MAX} 个字符"),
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

    Ok(PostInput {
        name: name.to_string(),
        description: description.to_string(),
        sort: draft.sort,
        status: draft.status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, description: &str) -> PostDraft {
        PostDraft {
            name: name.into(),
            description: description.into(),
            sort: 0,
            status: 1,
        }
    }

    #[test]
    fn requires_name_and_description() {
        assert!(normalize(&draft("研发工程师", "负责研发")).is_ok());
        assert!(normalize(&draft("  ", "负责研发")).is_err());
        assert!(normalize(&draft("研发工程师", "   ")).is_err());
    }

    #[test]
    fn trims_name_and_description() {
        let input = normalize(&draft("  研发工程师  ", "  负责研发  ")).unwrap();
        assert_eq!(input.name, "研发工程师");
        assert_eq!(input.description, "负责研发");
    }

    #[test]
    fn enforces_length_limits() {
        let name = "岗".repeat(NAME_MAX);
        let description = "说".repeat(DESCRIPTION_MAX);
        assert!(normalize(&draft(&name, &description)).is_ok());
        assert!(normalize(&draft(&"岗".repeat(NAME_MAX + 1), &description)).is_err());
        assert!(normalize(&draft(&name, &"说".repeat(DESCRIPTION_MAX + 1))).is_err());
    }

    #[test]
    fn rejects_invalid_status_and_sort() {
        let mut value = draft("研发工程师", "负责研发");
        value.status = 2;
        assert!(normalize(&value).is_err());
        value.status = 1;
        value.sort = -1;
        assert!(normalize(&value).is_err());
    }
}
