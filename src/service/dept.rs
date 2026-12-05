use std::collections::{HashMap, HashSet};

use crate::domain::{Dept, DeptInput, DeptRepository, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool, in_dept_subtree};

/// 部门类型（宽松标签，不约束父子组合）
pub const DEPT_TYPES: [&str; 4] = ["group", "department", "project", "team"];

const NAME_MAX: usize = 64;
const LEADER_MAX: usize = 64;

/// 部门写入草稿：由接口层反序列化后传入。
#[derive(Debug, Clone)]
pub struct DeptDraft {
    /// 父部门 id，None 表示根部门
    pub pid: Option<i64>,
    /// 部门名称，同级唯一
    pub name: String,
    /// 部门类型，限于 DEPT_TYPES
    pub dept_type: String,
    /// 排序值，不能为负
    pub sort: i32,
    /// 负责人，可为空
    pub leader: Option<String>,
    /// 状态：1 启用，0 停用
    pub status: i16,
}

/// 部门树节点。
#[derive(Debug, Clone)]
pub struct DeptNode {
    /// 部门实体
    pub dept: Dept,
    /// 子部门节点
    pub children: Vec<DeptNode>,
}

/// 部门领域服务：树形范围、移动防环与删除保护集中在此。
pub struct DeptService<'a> {
    depts: &'a dyn DeptRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> DeptService<'a> {
    /// 绑定部门与工具仓储。
    pub fn new(depts: &'a dyn DeptRepository, tools: &'a dyn ToolRepository) -> Self {
        Self { depts, tools }
    }

    /// 调用者可见的部门树：super 全量，其余为自身部门子树。
    pub async fn tree(&self, caller: &CallerContext) -> Result<Vec<DeptNode>, AppError> {
        ensure_tool(caller, self.tools, "dept.list").await?;
        let depts = if caller.is_super {
            self.depts.list_all().await?
        } else {
            match caller.dept_id {
                Some(root) => self.depts.list_subtree(root).await?,
                None => Vec::new(),
            }
        };
        Ok(build_dept_tree(depts))
    }

    /// 按 id 查询部门：越出调用者子树按不存在处理。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<Dept, AppError> {
        ensure_tool(caller, self.tools, "dept.get").await?;
        let dept = self
            .depts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("dept.not_found", "部门不存在"))?;
        if !in_dept_subtree(caller, dept.id) {
            return Err(AppError::not_found("dept.not_found", "部门不存在"));
        }
        Ok(dept)
    }

    /// 新增部门，非 super 只能落在自身子树内。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &DeptDraft,
    ) -> Result<Dept, AppError> {
        ensure_tool(caller, self.tools, "dept.create").await?;
        let input = self.build_input(caller, draft, None, None).await?;
        Ok(self.depts.create(&input).await?)
    }

    /// 编辑部门，禁止移动到自身子部门下。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &DeptDraft,
    ) -> Result<Dept, AppError> {
        ensure_tool(caller, self.tools, "dept.update").await?;
        let existing = self
            .depts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("dept.not_found", "部门不存在"))?;

        if !caller.is_super && !in_dept_subtree(caller, id) {
            return Err(AppError::forbidden(
                "dept.forbidden_modify",
                "无权修改该部门",
            ));
        }

        if let Some(pid) = draft.pid {
            if pid == id {
                return Err(AppError::bad_request(
                    "dept.parent_self",
                    "父级部门不能是自身",
                ));
            }
            if self.depts.is_descendant_of(pid, id).await? {
                return Err(AppError::bad_request(
                    "dept.move_to_descendant",
                    "不能把部门移动到自己的子部门下",
                ));
            }
        }

        let input = self
            .build_input(caller, draft, Some(id), existing.pid)
            .await?;
        self.depts
            .update(id, &input)
            .await?
            .ok_or_else(|| AppError::not_found("dept.not_found", "部门不存在"))
    }

    /// 删除部门，存在下级节点或未删除用户时拒绝。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "dept.delete").await?;
        let existing = self
            .depts
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("dept.not_found", "部门不存在"))?;
        if !caller.is_super && !in_dept_subtree(caller, id) {
            return Err(AppError::forbidden(
                "dept.forbidden_delete",
                "无权删除该部门",
            ));
        }
        // 主根部门是系统默认归属锚点，删除会使默认归属与角色归属失去落点
        if existing.pid.is_none() && self.depts.root_id().await? == Some(id) {
            return Err(AppError::bad_request(
                "dept.root_forbidden",
                "根部门不允许删除",
            ));
        }
        if self.depts.count_children(id).await? > 0 {
            return Err(AppError::bad_request(
                "dept.has_children",
                "该部门存在下级节点，请先移除下级节点",
            ));
        }
        if self.depts.count_users(id).await? > 0 {
            return Err(AppError::bad_request(
                "dept.has_users",
                "该部门下仍有用户，请先调整用户归属",
            ));
        }
        if !self.depts.delete(id).await? {
            if self.depts.count_children(id).await? > 0 {
                return Err(AppError::bad_request(
                    "dept.has_children",
                    "该部门存在下级节点，请先移除下级节点",
                ));
            }
            if self.depts.count_users(id).await? > 0 {
                return Err(AppError::bad_request(
                    "dept.has_users",
                    "该部门下仍有用户，请先调整用户归属",
                ));
            }
            return Err(AppError::not_found("dept.not_found", "部门不存在"));
        }
        Ok(())
    }

    async fn build_input(
        &self,
        caller: &CallerContext,
        draft: &DeptDraft,
        exclude_id: Option<i64>,
        current_pid: Option<i64>,
    ) -> Result<DeptInput, AppError> {
        validate_dept(draft)?;
        let name = draft.name.trim().to_string();
        let dept_type = draft.dept_type.trim().to_string();

        // 新建（无当前父级）必须显式落在调用者子树内；移动时只校验新父级
        if !caller.is_super && (current_pid.is_none() || draft.pid != current_pid) {
            match draft.pid {
                Some(pid) if in_dept_subtree(caller, pid) => {}
                _ => {
                    return Err(AppError::forbidden(
                        "dept.scope_forbidden",
                        "只能在本人所在部门子树内维护部门",
                    ));
                }
            }
        }

        if let Some(pid) = draft.pid
            && self.depts.find(pid).await?.is_none()
        {
            return Err(AppError::not_found("dept.parent_missing", "父级部门不存在"));
        }

        if self.depts.name_exists(draft.pid, &name, exclude_id).await? {
            return Err(AppError::bad_request(
                "dept.name_exists",
                "同级部门名称已存在",
            ));
        }

        Ok(DeptInput {
            pid: draft.pid,
            name,
            dept_type,
            sort: draft.sort,
            leader: normalize_optional(draft.leader.as_deref()),
            status: draft.status,
        })
    }
}

/// 字段校验：类型必须在四种标签内，父子组合不做限制。
pub fn validate_dept(draft: &DeptDraft) -> Result<(), AppError> {
    if draft.name.trim().is_empty() {
        return Err(AppError::bad_request(
            "dept.name_required",
            "部门名称不能为空",
        ));
    }
    if draft.name.trim().chars().count() > NAME_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("部门名称长度不能超过 {NAME_MAX} 个字符"),
        ));
    }
    if !DEPT_TYPES.contains(&draft.dept_type.trim()) {
        return Err(AppError::bad_request(
            "dept.type_invalid",
            "部门类型只能为 group / department / project / team",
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
    if draft
        .leader
        .as_deref()
        .map(str::trim)
        .is_some_and(|leader| leader.chars().count() > LEADER_MAX)
    {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("负责人长度不能超过 {LEADER_MAX} 个字符"),
        ));
    }
    Ok(())
}

/// 平铺部门列表转树；父节点不在集合内的节点作为根返回。
pub fn build_dept_tree(depts: Vec<Dept>) -> Vec<DeptNode> {
    let ids: HashSet<i64> = depts.iter().map(|dept| dept.id).collect();
    let mut grouped: HashMap<Option<i64>, Vec<Dept>> = HashMap::new();
    for dept in depts {
        let parent = dept.pid.filter(|pid| ids.contains(pid));
        grouped.entry(parent).or_default().push(dept);
    }

    fn take(parent: Option<i64>, grouped: &mut HashMap<Option<i64>, Vec<Dept>>) -> Vec<DeptNode> {
        let mut nodes: Vec<DeptNode> = grouped
            .remove(&parent)
            .unwrap_or_default()
            .into_iter()
            .map(|dept| DeptNode {
                dept,
                children: Vec::new(),
            })
            .collect();
        for node in &mut nodes {
            node.children = take(Some(node.dept.id), grouped);
        }
        nodes
    }

    take(None, &mut grouped)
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
    use chrono::Utc;

    fn draft(name: &str, dept_type: &str) -> DeptDraft {
        DeptDraft {
            pid: None,
            name: name.into(),
            dept_type: dept_type.into(),
            sort: 0,
            leader: None,
            status: 1,
        }
    }

    fn dept(id: i64, pid: Option<i64>, name: &str) -> Dept {
        Dept {
            id,
            pid,
            ancestors: "0".into(),
            name: name.into(),
            dept_type: "department".into(),
            sort: 0,
            leader: None,
            status: 1,
            user_count: 0,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn accepts_all_four_types_with_any_parent_combo() {
        for kind in DEPT_TYPES {
            assert!(validate_dept(&draft("研发部", kind)).is_ok(), "{kind}");
        }
        let mut value = draft("研发部", "group");
        value.pid = Some(99);
        assert!(validate_dept(&value).is_ok());
    }

    #[test]
    fn rejects_blank_name_unknown_type_and_bad_status() {
        assert!(validate_dept(&draft("  ", "group")).is_err());
        assert!(validate_dept(&draft("研发部", "branch")).is_err());
        let mut value = draft("研发部", "team");
        value.status = 2;
        assert!(validate_dept(&value).is_err());
        value.status = 1;
        value.sort = -1;
        assert!(validate_dept(&value).is_err());
    }

    #[test]
    fn builds_tree_and_keeps_orphans_as_roots() {
        let tree = build_dept_tree(vec![
            dept(1, None, "集团"),
            dept(2, Some(1), "研发部"),
            dept(3, Some(2), "平台组"),
            dept(9, Some(404), "游离部门"),
        ]);
        assert_eq!(tree.len(), 2);
        assert_eq!(tree[0].dept.id, 1);
        assert_eq!(tree[0].children[0].dept.id, 2);
        assert_eq!(tree[0].children[0].children[0].dept.id, 3);
        assert_eq!(tree[1].dept.id, 9);
    }
}
