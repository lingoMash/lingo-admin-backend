use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{
    ScopeCondition, User, UserAuthState, UserCreateInput, UserLabel, UserPage, UserPageQuery,
    UserRepository, UserUpdateInput,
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
    must_change_password: bool,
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
            must_change_password: row.must_change_password,
            remark: row.remark,
            create_by: row.create_by,
            create_time: row.create_time,
            update_by: row.update_by,
            update_time: row.update_time,
        }
    }
}

#[derive(Debug, FromRow)]
struct AuthStateRow {
    user_name: String,
    status: i16,
    token_version: i64,
    must_change_password: bool,
}

#[derive(Debug, FromRow)]
struct UserLabelRow {
    id: i64,
    user_name: String,
    nickname: Option<String>,
}

macro_rules! user_columns {
    () => {
        "u.id, u.dept_id, u.post_id, u.user_name, u.password_hash, u.nickname, u.avatar, u.gender, u.email, u.tel, u.status, u.must_change_password, u.remark, u.create_by, u.create_time, u.update_by, u.update_time"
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

#[async_trait]
impl UserRepository for PgStore {
    async fn find_by_username(&self, user_name: &str) -> anyhow::Result<Option<User>> {
        let row = sqlx::query_as::<_, UserRow>(SQL_FIND_BY_USERNAME)
            .bind(user_name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn auth_state(&self, id: i64) -> anyhow::Result<Option<UserAuthState>> {
        let row = sqlx::query_as::<_, AuthStateRow>(
            "SELECT user_name, status, token_version, must_change_password
             FROM sys_user WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| UserAuthState {
            user_name: row.user_name,
            status: row.status,
            token_version: row.token_version,
            must_change_password: row.must_change_password,
        }))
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

    async fn list_labels_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<UserLabel>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // 出口翻译不排除逻辑删除账号：历史日志仍需显示归属人名称
        let rows = sqlx::query_as::<_, UserLabelRow>(
            "SELECT id, user_name, nickname FROM sys_user WHERE id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| UserLabel {
                id: row.id,
                user_name: row.user_name,
                nickname: row.nickname,
            })
            .collect())
    }

    async fn visible_labels(
        &self,
        ids: &[i64],
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<UserLabel>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "SELECT u.id, u.user_name, u.nickname FROM sys_user u
             WHERE u.deleted_at IS NULL AND u.id = ANY(",
        );
        qb.push_bind(ids.to_vec()).push(") AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(")");
        let rows = qb
            .build_query_as::<UserLabelRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| UserLabel {
                id: row.id,
                user_name: row.user_name,
                nickname: row.nickname,
            })
            .collect())
    }

    async fn bump_token_version(
        &self,
        id: i64,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<i64>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "UPDATE sys_user u SET token_version = token_version + 1, update_by = ",
        );
        qb.push_bind(update_by)
            .push(", update_time = now() WHERE u.id = ")
            .push_bind(id)
            .push(" AND u.deleted_at IS NULL AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(") RETURNING u.token_version");
        let version: Option<(i64,)> = qb
            .build_query_as::<(i64,)>()
            .fetch_optional(&self.pool)
            .await?;
        Ok(version.map(|row| row.0))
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
                (id, dept_id, post_id, user_name, password_hash, nickname, gender, email, tel, remark, status, must_change_password, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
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
        .bind(input.must_change_password)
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
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<User>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut tx = self.pool.begin().await?;

        let mut qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("UPDATE sys_user u SET nickname = ");
        qb.push_bind(input.profile.nickname.as_deref())
            .push(", gender = ")
            .push_bind(input.profile.gender)
            .push("::smallint, email = ")
            .push_bind(input.profile.email.as_deref())
            .push(", tel = ")
            .push_bind(input.profile.tel.as_deref())
            .push(", remark = ")
            .push_bind(input.profile.remark.as_deref())
            .push(", dept_id = COALESCE(")
            .push_bind(input.dept_id)
            .push(", dept_id), post_id = COALESCE(")
            .push_bind(input.post_id)
            .push(", post_id), status = COALESCE(")
            .push_bind(input.status)
            .push(", status), update_by = ")
            .push_bind(update_by)
            .push(", update_time = now() WHERE u.id = ")
            .push_bind(id)
            .push(" AND u.deleted_at IS NULL AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(
            ") RETURNING id, dept_id, post_id, user_name, password_hash, nickname, avatar, gender, email, tel,
                       status, must_change_password, remark, create_by, create_time, update_by, update_time",
        );
        let row = qb
            .build_query_as::<UserRow>()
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
        must_change_password: bool,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("UPDATE sys_user u SET password_hash = ");
        qb.push_bind(password_hash)
            .push(", must_change_password = ")
            .push_bind(must_change_password)
            .push(", token_version = token_version + 1, update_by = ")
            .push_bind(update_by)
            .push(", update_time = now() WHERE u.id = ")
            .push_bind(id)
            .push(" AND u.deleted_at IS NULL AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(")");
        let result = qb.build().execute(&self.pool).await?;
        Ok(result.rows_affected() == 1)
    }

    async fn update_avatar(&self, id: i64, avatar: Option<&str>) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE sys_user SET avatar = $2, update_time = now()
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(avatar)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn update_status(
        &self,
        id: i64,
        status: i16,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("UPDATE sys_user u SET status = ");
        qb.push_bind(status)
            .push(", token_version = token_version + 1, update_by = ")
            .push_bind(update_by)
            .push(", update_time = now() WHERE u.id = ")
            .push_bind(id)
            .push(" AND u.deleted_at IS NULL AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(")");
        let result = qb.build().execute(&self.pool).await?;
        Ok(result.rows_affected() == 1)
    }

    async fn soft_delete(
        &self,
        id: i64,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "UPDATE sys_user u SET deleted_at = now(), status = 0, token_version = token_version + 1, update_by = ",
        );
        qb.push_bind(update_by)
            .push(", update_time = now() WHERE u.id = ")
            .push_bind(id)
            .push(" AND u.deleted_at IS NULL AND (");
        push_user_scope(&mut qb, &resolved);
        qb.push(")");
        let result = qb.build().execute(&self.pool).await?;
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

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::UserProfileInput;
    use crate::infra::db::test_db;

    #[tokio::test]
    async fn writes_apply_scope_condition() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());

        let actor = test_db::user_with_tools(&pool, &ids, &[]).await;
        let target = test_db::user_with_tools(&pool, &ids, &[]).await;
        let input = UserUpdateInput {
            profile: UserProfileInput {
                nickname: Some("越权改名".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let self_scope = ScopeCondition::SelfOnly { user_id: actor };

        // 范围外的写入即使直达仓储也必须落空
        assert!(
            store
                .update(target, &input, actor, &self_scope)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            !store
                .update_status(target, 0, actor, &self_scope)
                .await
                .unwrap()
        );
        assert!(
            !store
                .update_password(target, "x", false, actor, &self_scope)
                .await
                .unwrap()
        );
        assert!(!store.soft_delete(target, actor, &self_scope).await.unwrap());

        // 全部范围可正常写入
        assert!(
            store
                .update(target, &input, actor, &ScopeCondition::All)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn label_lookup_includes_soft_deleted_users() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let user = test_db::user_with_tools(&pool, &ids, &[]).await;
        assert!(
            store
                .soft_delete(user, user, &ScopeCondition::All)
                .await
                .unwrap()
        );

        let labels = store
            .list_labels_by_ids(&[user, ids.next_id().unwrap()])
            .await
            .unwrap();
        assert_eq!(labels.len(), 1, "已逻辑删除用户仍可翻译");
        assert_eq!(labels[0].id, user);
        assert_eq!(labels[0].user_name, format!("pg_user_{user}"));
    }

    #[tokio::test]
    async fn avatar_update_targets_own_row_only() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let user = test_db::user_with_tools(&pool, &ids, &[]).await;

        assert!(store.update_avatar(user, Some("9001")).await.unwrap());
        let found = store.find_by_id(user).await.unwrap().unwrap();
        assert_eq!(found.avatar.as_deref(), Some("9001"));

        assert!(
            !store
                .update_avatar(ids.next_id().unwrap(), Some("9002"))
                .await
                .unwrap(),
            "不存在的用户不命中"
        );
        assert!(store.update_avatar(user, None).await.unwrap());
        assert!(
            store
                .find_by_id(user)
                .await
                .unwrap()
                .unwrap()
                .avatar
                .is_none()
        );
    }

    #[tokio::test]
    async fn token_version_bumps_on_password_and_status_change() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let user = test_db::user_with_tools(&pool, &ids, &[]).await;

        let before = store.auth_state(user).await.unwrap().unwrap();
        assert!(
            store
                .update_password(user, "x", false, user, &ScopeCondition::All)
                .await
                .unwrap()
        );
        let after_password = store.auth_state(user).await.unwrap().unwrap();
        assert_eq!(after_password.token_version, before.token_version + 1);

        assert!(
            store
                .update_status(user, 0, user, &ScopeCondition::All)
                .await
                .unwrap()
        );
        let after_status = store.auth_state(user).await.unwrap().unwrap();
        assert_eq!(after_status.token_version, after_password.token_version + 1);
        assert_eq!(after_status.status, 0);
    }

    #[tokio::test]
    async fn bump_token_version_returns_new_version_and_respects_scope() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let actor = test_db::user_with_tools(&pool, &ids, &[]).await;
        let target = test_db::user_with_tools(&pool, &ids, &[]).await;

        let before = store
            .auth_state(target)
            .await
            .unwrap()
            .unwrap()
            .token_version;
        let self_scope = ScopeCondition::SelfOnly { user_id: actor };
        assert!(
            store
                .bump_token_version(target, actor, &self_scope)
                .await
                .unwrap()
                .is_none(),
            "范围外不命中"
        );

        let bumped = store
            .bump_token_version(target, actor, &ScopeCondition::All)
            .await
            .unwrap();
        assert_eq!(bumped, Some(before + 1));
        assert_eq!(
            store
                .auth_state(target)
                .await
                .unwrap()
                .unwrap()
                .token_version,
            before + 1
        );
    }

    #[tokio::test]
    async fn visible_labels_apply_scope_and_skip_deleted_users() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let visible = test_db::user_with_tools(&pool, &ids, &[]).await;
        let hidden = test_db::user_with_tools(&pool, &ids, &[]).await;

        let labels = store
            .visible_labels(
                &[visible, hidden],
                &ScopeCondition::SelfOnly { user_id: visible },
            )
            .await
            .unwrap();
        assert_eq!(labels.len(), 1);
        assert_eq!(labels[0].id, visible);
        assert_eq!(labels[0].user_name, format!("pg_user_{visible}"));

        assert!(
            store
                .visible_labels(&[], &ScopeCondition::All)
                .await
                .unwrap()
                .is_empty()
        );

        assert!(
            store
                .soft_delete(visible, visible, &ScopeCondition::All)
                .await
                .unwrap()
        );
        assert!(
            store
                .visible_labels(&[visible], &ScopeCondition::All)
                .await
                .unwrap()
                .is_empty(),
            "已删除用户不进入在线列表"
        );
    }
}
