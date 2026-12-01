use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};

use crate::domain::{
    KbAccess, KbDocument, KbDocumentDraft, KbDocumentPage, KbDocumentQuery, KbDocumentUpdate,
    KbFolder, KbFolderDraft, KbFolderUpdate, KbGrantLevel, KbSpace, KbSpaceDraft, KbSpaceGrant,
    KbSpaceQuery, KbSpaceType, KnowledgeRepository,
};

use super::PgStore;
use super::scope_sql::{push_kb_level_expr, push_kb_scope};

/// 存量库增量建表：空库在快照之后同样执行一次。
const KNOWLEDGE_SCHEMA: &str = include_str!("../../../sql/knowledge_module.sql");

/// 建表咨询锁：并行测试会同时触发迁移，串行化 `CREATE TABLE IF NOT EXISTS`。
const KNOWLEDGE_SCHEMA_LOCK: i64 = 20261201;

/// 知识库表结构：只建表与索引，不写业务数据。
pub(crate) async fn ensure_schema(pool: &PgPool) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(KNOWLEDGE_SCHEMA_LOCK)
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(KNOWLEDGE_SCHEMA).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

const SPACE_RETURNING: &str = "id, name, description, space_type, owner_id, dept_id, status,
     created_by, created_at, updated_by, updated_at";

const FOLDER_RETURNING: &str = "id, space_id, parent_id, name, ancestors, summary, summary_status,
     summary_version, doc_count, sort, created_by, created_at, updated_by, updated_at";

const DOCUMENT_RETURNING: &str = "id, space_id, folder_id, title, doc_type, file_id, source_type,
     external_id, source_url, content_hash, status, chunk_count, error_msg, created_by,
     created_at, updated_by, updated_at";

#[derive(Debug, FromRow)]
struct SpaceRow {
    id: i64,
    name: String,
    description: Option<String>,
    space_type: i16,
    owner_id: i64,
    dept_id: Option<i64>,
    status: i16,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
    grant_level: i16,
}

impl From<SpaceRow> for KbSpace {
    fn from(row: SpaceRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            space_type: KbSpaceType::from_i16(row.space_type).unwrap_or(KbSpaceType::Personal),
            owner_id: row.owner_id,
            dept_id: row.dept_id,
            status: row.status,
            grant_level: KbGrantLevel::from_i16(row.grant_level).unwrap_or(KbGrantLevel::Read),
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct FolderRow {
    id: i64,
    space_id: i64,
    parent_id: Option<i64>,
    name: String,
    ancestors: String,
    summary: Option<String>,
    summary_status: i16,
    summary_version: i32,
    doc_count: i32,
    sort: i32,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<FolderRow> for KbFolder {
    fn from(row: FolderRow) -> Self {
        Self {
            id: row.id,
            space_id: row.space_id,
            parent_id: row.parent_id,
            name: row.name,
            ancestors: row.ancestors,
            summary: row.summary,
            summary_status: row.summary_status,
            summary_version: row.summary_version,
            doc_count: row.doc_count,
            sort: row.sort,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct DocumentRow {
    id: i64,
    space_id: i64,
    folder_id: i64,
    title: String,
    doc_type: String,
    file_id: Option<i64>,
    source_type: String,
    external_id: Option<String>,
    source_url: Option<String>,
    content_hash: Option<String>,
    status: i16,
    chunk_count: i32,
    error_msg: Option<String>,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<DocumentRow> for KbDocument {
    fn from(row: DocumentRow) -> Self {
        Self {
            id: row.id,
            space_id: row.space_id,
            folder_id: row.folder_id,
            title: row.title,
            doc_type: row.doc_type,
            file_id: row.file_id,
            source_type: row.source_type,
            external_id: row.external_id,
            source_url: row.source_url,
            content_hash: row.content_hash,
            status: row.status,
            chunk_count: row.chunk_count,
            error_msg: row.error_msg,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct GrantRow {
    id: i64,
    space_id: i64,
    role_id: i64,
    role_code: String,
    role_name: String,
    grant_level: i16,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<GrantRow> for KbSpaceGrant {
    fn from(row: GrantRow) -> Self {
        Self {
            id: row.id,
            space_id: row.space_id,
            role_id: row.role_id,
            role_code: row.role_code,
            role_name: row.role_name,
            grant_level: KbGrantLevel::from_i16(row.grant_level).unwrap_or(KbGrantLevel::Read),
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// 由父目录 ancestors 与父目录 id 计算子目录 ancestors（始终以 `/` 开头与结尾）。
fn child_ancestors(parent_ancestors: &str, parent_id: i64) -> String {
    format!("{}/{parent_id}/", parent_ancestors.trim_end_matches('/'))
}

/// 目录自身的路径：根目录为 `/id/`，子目录为 `祖先/id/`。
fn folder_path(ancestors: &str, id: i64) -> String {
    child_ancestors(ancestors, id)
}

/// 空间查询的列与有效等级表达式：别名固定为 `s`。
fn push_space_select(qb: &mut QueryBuilder<'_, Postgres>, access: &KbAccess) {
    qb.push(
        "SELECT s.id, s.name, s.description, s.space_type, s.owner_id, s.dept_id, s.status,
             s.created_by, s.created_at, s.updated_by, s.updated_at, ",
    );
    push_kb_level_expr(qb, access);
    qb.push(" AS grant_level FROM kb_space s");
}

/// 文档筛选条件：别名固定为 `d`。
fn push_document_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &KbDocumentQuery) {
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        qb.push(" AND d.title ILIKE ")
            .push_bind(format!("%{keyword}%"));
    }
    if let Some(status) = query.status {
        qb.push(" AND d.status = ").push_bind(status);
    }
    if let Some(folder_id) = query.folder_id {
        qb.push(" AND d.folder_id = ").push_bind(folder_id);
    }
}

#[async_trait]
impl KnowledgeRepository for PgStore {
    async fn list_spaces(
        &self,
        access: &KbAccess,
        query: &KbSpaceQuery,
    ) -> anyhow::Result<Vec<KbSpace>> {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new("");
        push_space_select(&mut qb, access);
        qb.push(" WHERE s.deleted_at IS NULL AND (");
        push_kb_scope(&mut qb, access, KbGrantLevel::Read);
        qb.push(")");
        if let Some(keyword) = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            qb.push(" AND s.name ILIKE ")
                .push_bind(format!("%{keyword}%"));
        }
        if let Some(space_type) = query.space_type {
            qb.push(" AND s.space_type = ")
                .push_bind(space_type.as_i16());
        }
        if let Some(status) = query.status {
            qb.push(" AND s.status = ").push_bind(status);
        }
        qb.push(" ORDER BY s.space_type, s.updated_at DESC, s.id DESC");
        let rows = qb
            .build_query_as::<SpaceRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_space(&self, access: &KbAccess, id: i64) -> anyhow::Result<Option<KbSpace>> {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new("");
        push_space_select(&mut qb, access);
        qb.push(" WHERE s.deleted_at IS NULL AND s.id = ")
            .push_bind(id)
            .push(" AND (");
        push_kb_scope(&mut qb, access, KbGrantLevel::Read);
        qb.push(")");
        let row = qb
            .build_query_as::<SpaceRow>()
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn create_space(&self, draft: &KbSpaceDraft, operator: i64) -> anyhow::Result<KbSpace> {
        let id = self.ids.next_id()?;
        let sql = format!(
            "INSERT INTO kb_space
                (id, name, description, space_type, owner_id, dept_id, status, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, 1, $7, $7)
             RETURNING {SPACE_RETURNING}, 4::smallint AS grant_level"
        );
        let row = sqlx::query_as::<_, SpaceRow>(&sql)
            .bind(id)
            .bind(&draft.name)
            .bind(&draft.description)
            .bind(draft.space_type.as_i16())
            .bind(operator)
            .bind(draft.dept_id)
            .bind(operator)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.into())
    }

    async fn update_space(
        &self,
        id: i64,
        name: &str,
        description: Option<&str>,
        operator: i64,
    ) -> anyhow::Result<Option<KbSpace>> {
        let sql = format!(
            "UPDATE kb_space
             SET name = $2, description = $3, updated_by = $4, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING {SPACE_RETURNING}, 4::smallint AS grant_level"
        );
        let row = sqlx::query_as::<_, SpaceRow>(&sql)
            .bind(id)
            .bind(name)
            .bind(description)
            .bind(operator)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn set_space_status(
        &self,
        id: i64,
        status: i16,
        operator: i64,
    ) -> anyhow::Result<Option<KbSpace>> {
        let sql = format!(
            "UPDATE kb_space
             SET status = $2, updated_by = $3, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING {SPACE_RETURNING}, 4::smallint AS grant_level"
        );
        let row = sqlx::query_as::<_, SpaceRow>(&sql)
            .bind(id)
            .bind(status)
            .bind(operator)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn delete_space(&self, id: i64, operator: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let deleted = sqlx::query(
            "UPDATE kb_space SET deleted_at = now(), updated_by = $2, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        if deleted.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        sqlx::query("DELETE FROM kb_chunk WHERE space_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE kb_document SET deleted_at = now(), updated_by = $2, updated_at = now()
             WHERE space_id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE kb_folder SET deleted_at = now(), updated_by = $2, updated_at = now()
             WHERE space_id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM kb_space_grant WHERE space_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn list_folders(&self, space_id: i64) -> anyhow::Result<Vec<KbFolder>> {
        let rows = sqlx::query_as::<_, FolderRow>(&format!(
            "SELECT {FOLDER_RETURNING} FROM kb_folder
             WHERE space_id = $1 AND deleted_at IS NULL
             ORDER BY sort, name, id"
        ))
        .bind(space_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_folder(&self, space_id: i64, id: i64) -> anyhow::Result<Option<KbFolder>> {
        let rows = sqlx::query_as::<_, FolderRow>(&format!(
            "SELECT {FOLDER_RETURNING} FROM kb_folder
             WHERE space_id = $1 AND id = $2 AND deleted_at IS NULL"
        ))
        .bind(space_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(rows.map(Into::into))
    }

    async fn folder_name_exists(
        &self,
        space_id: i64,
        parent_id: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM kb_folder
                WHERE space_id = $1 AND COALESCE(parent_id, 0) = COALESCE($2, 0)
                  AND name = $3 AND deleted_at IS NULL
                  AND ($4::bigint IS NULL OR id <> $4)
             )",
        )
        .bind(space_id)
        .bind(parent_id)
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn count_child_folders(&self, space_id: i64, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_folder
             WHERE space_id = $1 AND parent_id = $2 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn count_documents_in_folder(&self, space_id: i64, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_document
             WHERE space_id = $1 AND folder_id = $2 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn create_folder(
        &self,
        space_id: i64,
        draft: &KbFolderDraft,
        operator: i64,
    ) -> anyhow::Result<KbFolder> {
        let mut tx = self.pool.begin().await?;
        let ancestors = match draft.parent_id {
            None => String::new(),
            Some(parent_id) => {
                let parent: Option<(String,)> = sqlx::query_as(
                    "SELECT ancestors FROM kb_folder
                     WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
                )
                .bind(parent_id)
                .bind(space_id)
                .fetch_optional(&mut *tx)
                .await?;
                let Some((parent_ancestors,)) = parent else {
                    anyhow::bail!("父目录不存在");
                };
                child_ancestors(&parent_ancestors, parent_id)
            }
        };
        let id = self.ids.next_id()?;
        let sql = format!(
            "INSERT INTO kb_folder
                (id, space_id, parent_id, name, ancestors, sort, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
             RETURNING {FOLDER_RETURNING}"
        );
        let row = sqlx::query_as::<_, FolderRow>(&sql)
            .bind(id)
            .bind(space_id)
            .bind(draft.parent_id)
            .bind(&draft.name)
            .bind(&ancestors)
            .bind(draft.sort)
            .bind(operator)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.into())
    }

    async fn update_folder(
        &self,
        space_id: i64,
        id: i64,
        draft: &KbFolderUpdate,
        operator: i64,
    ) -> anyhow::Result<Option<KbFolder>> {
        let mut tx = self.pool.begin().await?;
        let current: Option<(String,)> = sqlx::query_as(
            "SELECT ancestors FROM kb_folder
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((old_ancestors,)) = current else {
            tx.rollback().await?;
            return Ok(None);
        };

        let new_ancestors = match draft.parent_id {
            None => String::new(),
            Some(parent_id) => {
                let parent: Option<(String,)> = sqlx::query_as(
                    "SELECT ancestors FROM kb_folder
                     WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
                )
                .bind(parent_id)
                .bind(space_id)
                .fetch_optional(&mut *tx)
                .await?;
                let Some((parent_ancestors,)) = parent else {
                    anyhow::bail!("父目录不存在");
                };
                if parent_id == id || parent_ancestors.contains(&format!("/{id}/")) {
                    anyhow::bail!("不能移动到自身或下级目录");
                }
                child_ancestors(&parent_ancestors, parent_id)
            }
        };

        let sql = format!(
            "UPDATE kb_folder
             SET parent_id = $2, name = $3, sort = $4, ancestors = $5,
                 summary_status = 0, updated_by = $6, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING {FOLDER_RETURNING}"
        );
        let row = sqlx::query_as::<_, FolderRow>(&sql)
            .bind(id)
            .bind(draft.parent_id)
            .bind(&draft.name)
            .bind(draft.sort)
            .bind(&new_ancestors)
            .bind(operator)
            .fetch_one(&mut *tx)
            .await?;

        // 目录自身路径变化时，同步全部子孙的 ancestors 前缀
        let old_path = folder_path(&old_ancestors, id);
        let new_path = folder_path(&new_ancestors, id);
        if old_path != new_path {
            sqlx::query(
                "UPDATE kb_folder
                 SET ancestors = $2 || substring(ancestors from $3),
                     summary_status = 0, updated_by = $4, updated_at = now()
                 WHERE space_id = $1 AND ancestors LIKE $5 || '%'
                   AND id <> $6 AND deleted_at IS NULL",
            )
            .bind(space_id)
            .bind(&new_path)
            .bind(i32::try_from(old_path.chars().count() + 1).unwrap_or(i32::MAX))
            .bind(operator)
            .bind(&old_path)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn delete_folder(&self, space_id: i64, id: i64, operator: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE kb_folder SET deleted_at = now(), updated_by = $3, updated_at = now()
             WHERE space_id = $1 AND id = $2 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .bind(id)
        .bind(operator)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn page_documents(
        &self,
        space_id: i64,
        query: &KbDocumentQuery,
    ) -> anyhow::Result<KbDocumentPage> {
        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM kb_document d WHERE d.space_id = ");
        count_qb
            .push_bind(space_id)
            .push(" AND d.deleted_at IS NULL");
        push_document_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
            "SELECT {DOCUMENT_RETURNING} FROM kb_document d WHERE d.space_id = "
        ));
        list_qb
            .push_bind(space_id)
            .push(" AND d.deleted_at IS NULL");
        push_document_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY d.updated_at DESC, d.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);
        let rows = list_qb
            .build_query_as::<DocumentRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(KbDocumentPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn find_document(&self, space_id: i64, id: i64) -> anyhow::Result<Option<KbDocument>> {
        let row = sqlx::query_as::<_, DocumentRow>(&format!(
            "SELECT {DOCUMENT_RETURNING} FROM kb_document
             WHERE space_id = $1 AND id = $2 AND deleted_at IS NULL"
        ))
        .bind(space_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn create_document(
        &self,
        space_id: i64,
        draft: &KbDocumentDraft,
        operator: i64,
    ) -> anyhow::Result<KbDocument> {
        let mut tx = self.pool.begin().await?;
        let folder_exists: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM kb_folder
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(draft.folder_id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        if folder_exists.is_none() {
            anyhow::bail!("目录不存在");
        }
        let id = self.ids.next_id()?;
        let sql = format!(
            "INSERT INTO kb_document
                (id, space_id, folder_id, title, doc_type, file_id, source_type, status,
                 created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 0, $8, $8)
             RETURNING {DOCUMENT_RETURNING}"
        );
        let row = sqlx::query_as::<_, DocumentRow>(&sql)
            .bind(id)
            .bind(space_id)
            .bind(draft.folder_id)
            .bind(&draft.title)
            .bind(&draft.doc_type)
            .bind(draft.file_id)
            .bind(&draft.source_type)
            .bind(operator)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query("UPDATE kb_folder SET doc_count = doc_count + 1 WHERE id = $1")
            .bind(draft.folder_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.into())
    }

    async fn update_document(
        &self,
        space_id: i64,
        id: i64,
        draft: &KbDocumentUpdate,
        operator: i64,
    ) -> anyhow::Result<Option<KbDocument>> {
        let mut tx = self.pool.begin().await?;
        let current: Option<(i64,)> = sqlx::query_as(
            "SELECT folder_id FROM kb_document
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((old_folder_id,)) = current else {
            tx.rollback().await?;
            return Ok(None);
        };
        let folder_exists: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM kb_folder
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(draft.folder_id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        if folder_exists.is_none() {
            anyhow::bail!("目录不存在");
        }
        let sql = format!(
            "UPDATE kb_document
             SET folder_id = $3, title = $4, updated_by = $5, updated_at = now()
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL
             RETURNING {DOCUMENT_RETURNING}"
        );
        let row = sqlx::query_as::<_, DocumentRow>(&sql)
            .bind(id)
            .bind(space_id)
            .bind(draft.folder_id)
            .bind(&draft.title)
            .bind(operator)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(None);
        };
        if old_folder_id != draft.folder_id {
            sqlx::query(
                "UPDATE kb_folder SET doc_count = GREATEST(doc_count - 1, 0) WHERE id = $1",
            )
            .bind(old_folder_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE kb_folder SET doc_count = doc_count + 1 WHERE id = $1")
                .bind(draft.folder_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn delete_document(&self, space_id: i64, id: i64, operator: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let current: Option<(i64,)> = sqlx::query_as(
            "SELECT folder_id FROM kb_document
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((folder_id,)) = current else {
            tx.rollback().await?;
            return Ok(false);
        };
        sqlx::query(
            "UPDATE kb_document SET deleted_at = now(), updated_by = $3, updated_at = now()
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(space_id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM kb_chunk WHERE doc_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE kb_folder SET doc_count = GREATEST(doc_count - 1, 0) WHERE id = $1")
            .bind(folder_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn list_grants(&self, space_id: i64) -> anyhow::Result<Vec<KbSpaceGrant>> {
        let rows = sqlx::query_as::<_, GrantRow>(
            "SELECT g.id, g.space_id, g.role_id, r.code AS role_code, r.name AS role_name,
                    g.grant_level, g.created_at, g.updated_at
             FROM kb_space_grant g
             JOIN sys_role r ON r.id = g.role_id
             WHERE g.space_id = $1
             ORDER BY g.grant_level DESC, g.role_id",
        )
        .bind(space_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn replace_grants(
        &self,
        space_id: i64,
        grants: &[(i64, i16)],
        operator: i64,
    ) -> anyhow::Result<Vec<KbSpaceGrant>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM kb_space_grant WHERE space_id = $1")
            .bind(space_id)
            .execute(&mut *tx)
            .await?;
        for (role_id, grant_level) in grants {
            sqlx::query(
                "INSERT INTO kb_space_grant
                    (id, space_id, role_id, grant_level, created_by, updated_by)
                 VALUES ($1, $2, $3, $4, $5, $5)",
            )
            .bind(self.ids.next_id()?)
            .bind(space_id)
            .bind(role_id)
            .bind(grant_level)
            .bind(operator)
            .execute(&mut *tx)
            .await?;
        }
        let rows = sqlx::query_as::<_, GrantRow>(
            "SELECT g.id, g.space_id, g.role_id, r.code AS role_code, r.name AS role_name,
                    g.grant_level, g.created_at, g.updated_at
             FROM kb_space_grant g
             JOIN sys_role r ON r.id = g.role_id
             WHERE g.space_id = $1
             ORDER BY g.grant_level DESC, g.role_id",
        )
        .bind(space_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;
    use crate::utils::id::Snowflake;

    const KB_TOOLS: &[&str] = &[
        "kb.read",
        "kb.ask",
        "kb.doc.create",
        "kb.doc.update",
        "kb.doc.delete",
        "kb.folder.manage",
        "kb.summary.edit",
        "kb.ingest",
        "kb.space.manage",
        "kb.grant.manage",
    ];

    /// 测试库不会启动对账，先补齐知识库工具，满足 `user_with_tools` 的前置条件。
    async fn register_tools(pool: &PgPool, ids: &Snowflake) {
        for name in KB_TOOLS {
            sqlx::query(
                "INSERT INTO sys_tool (id, name, description, status)
                 VALUES ($1, $2, $3, 'registered')
                 ON CONFLICT (name) DO UPDATE SET status = 'registered'",
            )
            .bind(ids.next_id().unwrap())
            .bind(*name)
            .bind(format!("测试工具 {name}"))
            .execute(pool)
            .await
            .unwrap();
        }
    }

    async fn role_of(pool: &PgPool, user_id: i64) -> i64 {
        let (role_id,): (i64,) =
            sqlx::query_as("SELECT role_id FROM sys_user_role WHERE user_id = $1 LIMIT 1")
                .bind(user_id)
                .fetch_one(pool)
                .await
                .unwrap();
        role_id
    }

    async fn dept_of(pool: &PgPool, user_id: i64) -> i64 {
        let (dept_id,): (i64,) = sqlx::query_as("SELECT dept_id FROM sys_user WHERE id = $1")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .unwrap();
        dept_id
    }

    #[tokio::test]
    async fn space_visibility_follows_baseline_and_grants() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;

        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let other_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let role_id = role_of(&pool, user_id).await;
        let dept_id = dept_of(&pool, user_id).await;
        let access = KbAccess {
            user_id,
            dept_ids: vec![dept_id],
            role_ids: vec![role_id],
            is_super: false,
        };

        let suffix = ids.next_id().unwrap();
        let personal = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("个人库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Personal,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();
        let department = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("部门库-{suffix}"),
                    description: Some("部门基线".to_string()),
                    space_type: KbSpaceType::Department,
                    dept_id: Some(dept_id),
                },
                other_id,
            )
            .await
            .unwrap();
        let company = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("公司库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                other_id,
            )
            .await
            .unwrap();
        let other_personal = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("他人个人库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Personal,
                    dept_id: None,
                },
                other_id,
            )
            .await
            .unwrap();

        let visible = store
            .list_spaces(&access, &KbSpaceQuery::default())
            .await
            .unwrap();
        let ids_visible: Vec<i64> = visible.iter().map(|space| space.id).collect();
        assert!(ids_visible.contains(&personal.id));
        assert!(ids_visible.contains(&department.id));
        assert!(ids_visible.contains(&company.id));
        assert!(
            !ids_visible.contains(&other_personal.id),
            "他人个人库不得出现在列表"
        );

        assert_eq!(
            store
                .find_space(&access, personal.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Manage,
            "owner 拥有管理等级"
        );
        assert_eq!(
            store
                .find_space(&access, department.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Ask,
            "部门基线只给读和问"
        );
        assert_eq!(
            store
                .find_space(&access, company.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Ask,
            "公司基线只给读和问"
        );
        assert!(
            store
                .find_space(&access, other_personal.id)
                .await
                .unwrap()
                .is_none(),
            "越权个人空间按不存在处理"
        );

        // 显式授予写等级后，部门空间从问提升到写
        sqlx::query(
            "INSERT INTO kb_space_grant (id, space_id, role_id, grant_level, created_by)
             VALUES ($1, $2, $3, 3, $4)",
        )
        .bind(ids.next_id().unwrap())
        .bind(department.id)
        .bind(role_id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            store
                .find_space(&access, department.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Write
        );

        // 个人空间的授权行不产生任何效果（纵深防御）
        sqlx::query(
            "INSERT INTO kb_space_grant (id, space_id, role_id, grant_level, created_by)
             VALUES ($1, $2, $3, 4, $4)",
        )
        .bind(ids.next_id().unwrap())
        .bind(other_personal.id)
        .bind(role_id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            store
                .find_space(&access, other_personal.id)
                .await
                .unwrap()
                .is_none(),
            "个人空间禁止 grant，等级不得提升"
        );

        let super_access = KbAccess {
            is_super: true,
            ..access.clone()
        };
        let all = store
            .list_spaces(&super_access, &KbSpaceQuery::default())
            .await
            .unwrap();
        assert!(
            all.iter().any(|space| space.id == other_personal.id),
            "super 可见全部空间"
        );

        for space_id in [personal.id] {
            assert!(store.delete_space(space_id, user_id).await.unwrap());
        }
        for space_id in [department.id, company.id, other_personal.id] {
            assert!(store.delete_space(space_id, other_id).await.unwrap());
        }
    }

    #[tokio::test]
    async fn folder_move_refreshes_descendants_and_document_counts() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("目录测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();

        let root = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "根目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let child = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: Some(root.id),
                    name: "子目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let grand = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: Some(child.id),
                    name: "孙目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let other = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "另一个根".to_string(),
                    sort: 1,
                },
                user_id,
            )
            .await
            .unwrap();
        assert_eq!(child.ancestors, format!("/{}/", root.id));
        assert_eq!(grand.ancestors, format!("/{}/{}/", root.id, child.id));
        assert!(
            store
                .folder_name_exists(space.id, None, "根目录", None)
                .await
                .unwrap(),
            "同父目录下名称唯一"
        );

        // 移动子目录：自身与孙目录的 ancestors 同步刷新
        store
            .update_folder(
                space.id,
                child.id,
                &KbFolderUpdate {
                    parent_id: Some(other.id),
                    name: "子目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let moved = store
            .find_folder(space.id, child.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moved.ancestors, format!("/{}/", other.id));
        let moved_grand = store
            .find_folder(space.id, grand.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            moved_grand.ancestors,
            format!("/{}/{}/", other.id, child.id)
        );

        let document = store
            .create_document(
                space.id,
                &KbDocumentDraft {
                    folder_id: grand.id,
                    title: "主板维修记录".to_string(),
                    doc_type: "markdown".to_string(),
                    file_id: None,
                    source_type: "upload".to_string(),
                },
                user_id,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .find_folder(space.id, grand.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            1
        );
        let page = store
            .page_documents(
                space.id,
                &KbDocumentQuery {
                    keyword: Some("维修".to_string()),
                    ..KbDocumentQuery::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.list[0].id, document.id);

        // 移动文档：旧目录减一，新目录加一
        store
            .update_document(
                space.id,
                document.id,
                &KbDocumentUpdate {
                    folder_id: other.id,
                    title: "主板维修记录（归档）".to_string(),
                },
                user_id,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .find_folder(space.id, grand.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            0
        );
        assert_eq!(
            store
                .find_folder(space.id, other.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            1
        );

        assert!(
            store
                .delete_document(space.id, document.id, user_id)
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .find_folder(space.id, other.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            0
        );

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }

    #[tokio::test]
    async fn grants_replace_returns_role_view() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let role_id = role_of(&pool, user_id).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("授权测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();

        let grants = store
            .replace_grants(space.id, &[(role_id, 2)], user_id)
            .await
            .unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].role_id, role_id);
        assert_eq!(grants[0].grant_level, KbGrantLevel::Ask);
        assert!(grants[0].role_code.starts_with("pg_role_"));

        let replaced = store.replace_grants(space.id, &[], user_id).await.unwrap();
        assert!(replaced.is_empty(), "整体替换为空表示清空授权");

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }
}
