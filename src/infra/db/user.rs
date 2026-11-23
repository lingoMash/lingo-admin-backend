use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{
    ScopeCondition, User, UserCreateInput, UserPage, UserPageQuery, UserRepository, UserUpdateInput,
};

use super::PgStore;
use super::scope_sql::push_user_scope;

#[derive(Debug, FromRow)]
struct UserRow {
    id: i64,
    dept_id: i64,
    post_id: Option<i64>,
    user_name: String,
    password_hash: String,
    nickname: Option<String>,
    avatar: Option<String>,
    gender: Option<i16>,
    email: Option<String>,
    tel: Option<String>,
    status: i16,
    remark: Option<String>,
    create_by: Option<i64>,
    create_time: DateTime<Utc>,
    update_by: Option<i64>,
    update_time: DateTime<Utc>,
}

impl From<UserRow> for User {
    fn from(row: UserRow) -> Self {
        Self {
            id: row.id,
            dept_id: row.dept_id,
            post_id: row.post_id,
            user_name: row.user_name,
            password_hash: row.password_hash,
            nickname: row.nickname,
            avatar: row.avatar,
            gender: row.gender,
            email: row.email,
            tel: row.tel,
            status: row.status,
            remark: row.remark,
            create_by: row.create_by,
            create_time: row.create_time,
            update_by: row.update_by,
            update_time: row.update_time,
        }
    }
}

macro_rules! user_columns {
    () => {
        "u.id, u.dept_id, u.post_id, u.user_name, u.password_hash, u.nickname, u.avatar, u.gender, u.email, u.tel, u.status, u.remark, u.create_by, u.create_time, u.update_by, u.update_time"
    };
}

const SQL_FIND_BY_USERNAME: &str = concat!(
    "SELECT ",
    user_columns!(),
    " FROM sys_user u WHERE u.user_name = $1 AND u.deleted_at IS NULL"
);
const SQL_FIND_BY_ID: &str = concat!(
    "SELECT ",
    user_columns!(),
    " FROM sys_user u WHERE u.id = $1 AND u.deleted_at IS NULL"
);
const SQL_UPDATE_PASSWORD: &str =
    "UPDATE sys_user SET password_hash = $2, update_by = $3, update_time = now()
     WHERE id = $1 AND deleted_at IS NULL";
const SQL_UPDATE_STATUS: &str =
    "UPDATE sys_user SET status = $2, update_by = $3, update_time = now()
     WHERE id = $1 AND deleted_at IS NULL";
const SQL_SOFT_DELETE: &str =
    "UPDATE sys_user SET deleted_at = now(), status = 0, update_by = $2, update_time = now()
     WHERE id = $1 AND deleted_at IS NULL";

#[async_trait]
impl UserRepository for PgStore {
    async fn find_by_username(&self, user_name: &str) -> anyhow::Result<Option<User>> {
        let row = sqlx::query_as::<_, UserRow>(SQL_FIND_BY_USERNAME)
            .bind(user_name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn user_name_taken(&self, user_name: &str) -> anyhow::Result<bool> {
        let (exists,): (bool,) =
            sqlx::query_as("SELECT EXISTS(SELECT 1 FROM sys_user WHERE user_name = $1)")
                .bind(user_name)
                .fetch_one(&self.pool)
                .await?;
        Ok(exists)
    }

    async fn find_by_id(&self, id: i64) -> anyhow::Result<Option<User>> {
        let row = sqlx::query_as::<_, UserRow>(SQL_FIND_BY_ID)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn find_by_id_scoped(
        &self,
        id: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<User>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            user_columns!(),
            " FROM sys_user u WHERE u.id = "
        ));
        qb.push_bind(id);
        qb.push(" AND u.deleted_at IS NULL AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(")");
        let row = qb
            .build_query_as::<UserRow>()
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn count(&self) -> anyhow::Result<i64> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM sys_user WHERE deleted_at IS NULL")
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }

    async fn page(
        &self,
        query: &UserPageQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<UserPage> {
        let resolved = self.resolve_scope(scope).await?;

        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM sys_user u WHERE u.deleted_at IS NULL AND (");
        push_user_scope(&mut count_qb, &resolved);
        count_qb.push(")");
        push_user_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            user_columns!(),
            " FROM sys_user u WHERE u.deleted_at IS NULL AND ("
        ));
        push_user_scope(&mut list_qb, &resolved);
        list_qb.push(")");
        push_user_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY u.id LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);

        let rows = list_qb
            .build_query_as::<UserRow>()
            .fetch_all(&self.pool)
            .await?;

        Ok(UserPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn create(&self, input: &UserCreateInput) -> anyhow::Result<User> {
        let mut tx = self.pool.begin().await?;
        let id = self.ids.next_id()?;

        sqlx::query(
            "INSERT INTO sys_user
                (id, dept_id, post_id, user_name, password_hash, nickname, gender, email, tel, remark, status, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id)
        .bind(input.dept_id)
        .bind(input.post_id)
        .bind(&input.user_name)
        .bind(&input.password_hash)
        .bind(&input.nickname)
        .bind(input.gender)
        .bind(&input.email)
        .bind(&input.tel)
        .bind(&input.remark)
        .bind(input.status)
        .bind(input.create_by)
        .execute(&mut *tx)
        .await?;

        if !input.role_ids.is_empty() {
            sqlx::query(
                "INSERT INTO sys_user_role (user_id, role_id)
                 SELECT $1, unnest($2::bigint[])
                 ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(&input.role_ids)
            .execute(&mut *tx)
            .await?;
        }

        let row = sqlx::query_as::<_, UserRow>(SQL_FIND_BY_ID)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.into())
    }

    async fn assign_role_by_code(&self, user_id: i64, role_code: &str) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO sys_user_role (user_id, role_id)
             SELECT $1, id FROM sys_role WHERE code = $2
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(role_code)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn update(
        &self,
        id: i64,
        input: &UserUpdateInput,
        update_by: i64,
    ) -> anyhow::Result<Option<User>> {
        let mut tx = self.pool.begin().await?;

        let row = sqlx::query_as::<_, UserRow>(
            "UPDATE sys_user SET
                nickname = $2, gender = $3::smallint, email = $4, tel = $5, remark = $6,
                dept_id = COALESCE($7, dept_id), post_id = COALESCE($8, post_id),
                status = COALESCE($9, status), update_by = $10, update_time = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING id, dept_id, post_id, user_name, password_hash, nickname, avatar, gender, email, tel,
                       status, remark, create_by, create_time, update_by, update_time",
        )
        .bind(id)
        .bind(input.profile.nickname.as_deref())
        .bind(input.profile.gender)
        .bind(input.profile.email.as_deref())
        .bind(input.profile.tel.as_deref())
        .bind(input.profile.remark.as_deref())
        .bind(input.dept_id)
        .bind(input.post_id)
        .bind(input.status)
        .bind(update_by)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        if let Some(role_ids) = &input.role_ids {
            sqlx::query("DELETE FROM sys_user_role WHERE user_id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            if !role_ids.is_empty() {
                sqlx::query(
                    "INSERT INTO sys_user_role (user_id, role_id)
                     SELECT $1, unnest($2::bigint[])
                     ON CONFLICT DO NOTHING",
                )
                .bind(id)
                .bind(role_ids)
                .execute(&mut *tx)
                .await?;
            }
        }

        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn update_password(
        &self,
        id: i64,
        password_hash: &str,
        update_by: i64,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(SQL_UPDATE_PASSWORD)
            .bind(id)
            .bind(password_hash)
            .bind(update_by)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn update_status(&self, id: i64, status: i16, update_by: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(SQL_UPDATE_STATUS)
            .bind(id)
            .bind(status)
            .bind(update_by)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn soft_delete(&self, id: i64, update_by: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(SQL_SOFT_DELETE)
            .bind(id)
            .bind(update_by)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }
}

/// 关键字、状态与部门筛选；部门集合由服务层按子树展开后传入。
fn push_user_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &UserPageQuery) {
    if let Some(keyword) = query.keyword.as_deref() {
        qb.push(" AND (u.user_name ILIKE ")
            .push_bind(format!("%{keyword}%"))
            .push(" OR COALESCE(u.nickname, '') ILIKE ")
            .push_bind(format!("%{keyword}%"))
            .push(")");
    }
    if let Some(status) = query.status {
        qb.push(" AND u.status = ").push_bind(status);
    }
    if let Some(dept_ids) = &query.dept_ids {
        if dept_ids.is_empty() {
            qb.push(" AND FALSE");
        } else {
            qb.push(" AND u.dept_id = ANY(")
                .push_bind(dept_ids.clone())
                .push(")");
        }
    }
}
