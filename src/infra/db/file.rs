use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{
    FileCreateInput, FilePage, FilePageQuery, FileRecord, FileRef, FileRepository, ScopeCondition,
};

use super::PgStore;
use super::scope_sql::{ResolvedScope, push_file_scope};

#[derive(Debug, FromRow)]
struct FileRow {
    id: i64,
    storage_id: i64,
    storage_name: String,
    driver: String,
    content_hash: String,
    name: String,
    ext: Option<String>,
    mime: Option<String>,
    size: i64,
    dept_id: i64,
    dept_name: Option<String>,
    create_by: i64,
    uploader_name: Option<String>,
    create_time: DateTime<Utc>,
}

impl From<FileRow> for FileRecord {
    fn from(row: FileRow) -> Self {
        Self {
            id: row.id,
            storage_id: row.storage_id,
            storage_name: row.storage_name,
            driver: row.driver,
            content_hash: row.content_hash,
            name: row.name,
            ext: row.ext,
            mime: row.mime,
            size: row.size,
            dept_id: row.dept_id,
            dept_name: row.dept_name,
            create_by: row.create_by,
            uploader_name: row.uploader_name,
            create_time: row.create_time,
        }
    }
}

#[derive(Debug, FromRow)]
struct FileRefRow {
    id: i64,
    storage_id: i64,
    content_hash: String,
    mime: Option<String>,
}

const FILE_SELECT: &str =
    "SELECT f.id, f.storage_id, s.name AS storage_name, s.driver, f.content_hash,
            f.name, f.ext, f.mime, f.size, f.dept_id, d.name AS dept_name, f.create_by,
            COALESCE(u.nickname, u.user_name) AS uploader_name, f.create_time
     FROM sys_file f
     JOIN sys_storage s ON s.id = f.storage_id
     LEFT JOIN sys_dept d ON d.id = f.dept_id
     LEFT JOIN sys_user u ON u.id = f.create_by";

fn push_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &FilePageQuery) {
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        qb.push(" AND f.name ILIKE ")
            .push_bind(format!("%{keyword}%"));
    }
    if let Some(storage_id) = query.storage_id {
        qb.push(" AND f.storage_id = ").push_bind(storage_id);
    }
    if let Some(mime) = query
        .mime
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        qb.push(" AND f.mime = ").push_bind(mime.to_string());
    }
}

#[async_trait]
impl FileRepository for PgStore {
    async fn page(
        &self,
        query: &FilePageQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<FilePage> {
        let resolved = self.resolve_scope(scope).await?;

        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM sys_file f WHERE (");
        push_file_scope(&mut count_qb, &resolved);
        count_qb.push(")");
        push_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(FILE_SELECT);
        list_qb.push(" WHERE (");
        push_file_scope(&mut list_qb, &resolved);
        list_qb.push(")");
        push_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY f.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);

        let rows = list_qb
            .build_query_as::<FileRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(FilePage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn find(&self, id: i64) -> anyhow::Result<Option<FileRecord>> {
        let sql = format!("{FILE_SELECT} WHERE f.id = $1");
        let row = sqlx::query_as::<_, FileRow>(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn list_refs_by_ids_scoped(
        &self,
        ids: &[i64],
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<FileRef>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "SELECT f.id, f.storage_id, f.content_hash, f.mime FROM sys_file f WHERE f.id = ANY(",
        );
        qb.push_bind(ids.to_vec()).push(") AND (");
        push_file_scope(&mut qb, &resolved);
        qb.push(")");
        let rows = qb
            .build_query_as::<FileRefRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| FileRef {
                id: row.id,
                storage_id: row.storage_id,
                content_hash: row.content_hash,
                mime: row.mime,
            })
            .collect())
    }

    async fn list_records_by_ids_scoped(
        &self,
        ids: &[i64],
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<FileRecord>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(FILE_SELECT);
        qb.push(" WHERE f.id = ANY(")
            .push_bind(ids.to_vec())
            .push(") AND (");
        push_file_scope(&mut qb, &resolved);
        qb.push(")");
        let rows = qb.build_query_as::<FileRow>().fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_scoped(
        &self,
        id: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<FileRecord>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(FILE_SELECT);
        qb.push(" WHERE f.id = ").push_bind(id).push(" AND (");
        push_file_scope(&mut qb, &resolved);
        qb.push(")");
        let row = qb
            .build_query_as::<FileRow>()
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn create(&self, input: &FileCreateInput) -> anyhow::Result<FileRecord> {
        let id = self.ids.next_id()?;
        let inserted: Option<i64> = sqlx::query_scalar(
            "INSERT INTO sys_file
                (id, storage_id, content_hash, name, ext, mime, size, dept_id, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (create_by, content_hash) DO NOTHING
             RETURNING id",
        )
        .bind(id)
        .bind(input.storage_id)
        .bind(&input.content_hash)
        .bind(&input.name)
        .bind(&input.ext)
        .bind(&input.mime)
        .bind(input.size)
        .bind(input.dept_id)
        .bind(input.create_by)
        .fetch_optional(&self.pool)
        .await?;

        // 并发上传同一内容时由唯一约束兜底：冲突即复用已有记录
        let id = match inserted {
            Some(id) => id,
            None => {
                self.find_by_uploader_hash(input.create_by, &input.content_hash)
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("文件去重冲突后未找到已有记录"))?
                    .id
            }
        };
        self.find(id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("文件记录写入后读取失败"))
    }

    async fn find_by_uploader_hash(
        &self,
        create_by: i64,
        content_hash: &str,
    ) -> anyhow::Result<Option<FileRecord>> {
        let sql = format!(
            "{FILE_SELECT} WHERE f.create_by = $1 AND f.content_hash = $2 ORDER BY f.id LIMIT 1"
        );
        let row = sqlx::query_as::<_, FileRow>(&sql)
            .bind(create_by)
            .bind(content_hash)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn delete_scoped(&self, id: i64, scope: &ScopeCondition) -> anyhow::Result<bool> {
        let resolved: ResolvedScope = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("DELETE FROM sys_file f WHERE f.id = ");
        qb.push_bind(id).push(" AND (");
        push_file_scope(&mut qb, &resolved);
        qb.push(")");
        let result = qb.build().execute(&self.pool).await?;
        Ok(result.rows_affected() == 1)
    }

    async fn count_by_hash(&self, storage_id: i64, content_hash: &str) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sys_file WHERE storage_id = $1 AND content_hash = $2",
        )
        .bind(storage_id)
        .bind(content_hash)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    async fn storage(pool: &sqlx::PgPool, ids: &crate::utils::id::Snowflake) -> i64 {
        let id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_storage (id, name, driver, root_path, status)
             VALUES ($1, $2, 'local', 'data/files', 1)",
        )
        .bind(id)
        .bind(format!("测试存储{id}"))
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn file_page_respects_scope_and_filters() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let storage_id = storage(&pool, &ids).await;
        let owner = test_db::user_with_tools(&pool, &ids, &[]).await;

        let created = store
            .create(&FileCreateInput {
                storage_id,
                content_hash: "aa".repeat(32),
                name: "测试文件.txt".into(),
                ext: Some("txt".into()),
                mime: Some("text/plain".into()),
                size: 12,
                dept_id: 0,
                create_by: owner,
            })
            .await
            .unwrap();
        assert_eq!(
            created.uploader_name.as_deref(),
            Some(format!("pg_user_{owner}").as_str())
        );

        let query = FilePageQuery {
            page: 1,
            page_size: 10,
            keyword: Some("测试".into()),
            storage_id: Some(storage_id),
            mime: None,
        };
        let own = store
            .page(&query, &ScopeCondition::SelfOnly { user_id: owner })
            .await
            .unwrap();
        assert_eq!(own.total, 1);

        let other = store
            .page(
                &query,
                &ScopeCondition::SelfOnly {
                    user_id: ids.next_id().unwrap(),
                },
            )
            .await
            .unwrap();
        assert_eq!(other.total, 0, "范围外文件不可见");

        assert_eq!(
            store
                .count_by_hash(storage_id, &created.content_hash)
                .await
                .unwrap(),
            1
        );
        let refs = store
            .list_refs_by_ids_scoped(&[created.id, ids.next_id().unwrap()], &ScopeCondition::All)
            .await
            .unwrap();
        assert_eq!(refs.len(), 1, "只返回存在的文件引用");
        assert_eq!(refs[0].id, created.id);
        assert_eq!(refs[0].storage_id, storage_id);
        assert_eq!(refs[0].content_hash, created.content_hash);
        assert!(
            !store
                .delete_scoped(
                    created.id,
                    &ScopeCondition::SelfOnly {
                        user_id: ids.next_id().unwrap()
                    }
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .delete_scoped(created.id, &ScopeCondition::SelfOnly { user_id: owner })
                .await
                .unwrap()
        );
        assert!(store.find(created.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn file_upload_dedupes_by_uploader_and_hash() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let storage_id = storage(&pool, &ids).await;
        let owner = test_db::user_with_tools(&pool, &ids, &[]).await;
        let other = test_db::user_with_tools(&pool, &ids, &[]).await;
        let hash = "cc".repeat(32);

        let input = FileCreateInput {
            storage_id,
            content_hash: hash.clone(),
            name: "首次上传.txt".into(),
            ext: Some("txt".into()),
            mime: Some("text/plain".into()),
            size: 8,
            dept_id: 0,
            create_by: owner,
        };
        let first = store.create(&input).await.unwrap();
        // 同一上传人同一哈希：唯一约束兜底，返回已有记录
        let again = store
            .create(&FileCreateInput {
                name: "重复上传.txt".into(),
                ..input.clone()
            })
            .await
            .unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(again.name, "首次上传.txt");

        let someone_else = store
            .create(&FileCreateInput {
                create_by: other,
                ..input
            })
            .await
            .unwrap();
        assert_ne!(someone_else.id, first.id, "不同上传人各自保留文件 id");

        let found = store
            .find_by_uploader_hash(owner, &hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.id, first.id);
        assert_eq!(store.count_by_hash(storage_id, &hash).await.unwrap(), 2);
    }
}
