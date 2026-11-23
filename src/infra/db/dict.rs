use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::{DictEntry, DictItem, DictRepository, DictType};

use super::PgStore;

#[derive(Debug, FromRow)]
struct DictTypeRow {
    id: i64,
    code: String,
    name: String,
    status: i16,
    remark: Option<String>,
    item_count: i64,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<DictTypeRow> for DictType {
    fn from(row: DictTypeRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            status: row.status,
            remark: row.remark,
            item_count: row.item_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct DictItemRow {
    id: i64,
    type_id: i64,
    label: String,
    value: String,
    sort: i32,
    status: i16,
    remark: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<DictItemRow> for DictItem {
    fn from(row: DictItemRow) -> Self {
        Self {
            id: row.id,
            type_id: row.type_id,
            label: row.label,
            value: row.value,
            sort: row.sort,
            status: row.status,
            remark: row.remark,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct DictEntryRow {
    type_code: String,
    id: i64,
    type_id: i64,
    label: String,
    value: String,
    sort: i32,
    status: i16,
    remark: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<DictEntryRow> for DictEntry {
    fn from(row: DictEntryRow) -> Self {
        Self {
            type_code: row.type_code,
            item: DictItem {
                id: row.id,
                type_id: row.type_id,
                label: row.label,
                value: row.value,
                sort: row.sort,
                status: row.status,
                remark: row.remark,
                created_at: row.created_at,
                updated_at: row.updated_at,
            },
        }
    }
}

macro_rules! dict_type_select {
    () => {
        "SELECT t.id, t.code, t.name, t.status, t.remark,
        (SELECT COUNT(*) FROM sys_dict_item i WHERE i.type_id = t.id) AS item_count,
        t.created_at, t.updated_at
     FROM sys_dict_type t"
    };
}

macro_rules! dict_item_columns {
    () => {
        "id, type_id, label, value, sort, status, remark, created_at, updated_at"
    };
}

macro_rules! dict_item_columns_aliased {
    () => {
        "i.id, i.type_id, i.label, i.value, i.sort, i.status, i.remark, i.created_at, i.updated_at"
    };
}

const SQL_LIST_TYPES: &str = concat!(dict_type_select!(), " ORDER BY t.id");
const SQL_FIND_TYPE: &str = concat!(dict_type_select!(), " WHERE t.id = $1");
const SQL_FIND_TYPE_BY_CODE: &str = concat!(dict_type_select!(), " WHERE t.code = $1");

const SQL_LIST_ENABLED_ENTRIES: &str = concat!(
    "SELECT t.code AS type_code, ",
    dict_item_columns_aliased!(),
    " FROM sys_dict_item i
             JOIN sys_dict_type t ON t.id = i.type_id
             WHERE t.status = 1 AND i.status = 1
             ORDER BY t.id, i.sort, i.id"
);
const SQL_LIST_ENABLED_ITEMS: &str = concat!(
    "SELECT ",
    dict_item_columns_aliased!(),
    " FROM sys_dict_item i
             JOIN sys_dict_type t ON t.id = i.type_id
             WHERE t.code = $1 AND t.status = 1 AND i.status = 1
             ORDER BY i.sort, i.id"
);
const SQL_LIST_ITEMS: &str = concat!(
    "SELECT ",
    dict_item_columns!(),
    " FROM sys_dict_item
             WHERE type_id = $1
             ORDER BY sort, id"
);
const SQL_CREATE_ITEM: &str = concat!(
    "INSERT INTO sys_dict_item (id, type_id, label, value, sort, status, remark)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING ",
    dict_item_columns!()
);
const SQL_UPDATE_ITEM: &str = concat!(
    "UPDATE sys_dict_item
             SET label = $2, value = $3, sort = $4, status = $5, remark = $6, updated_at = now()
             WHERE id = $1
             RETURNING ",
    dict_item_columns!()
);

#[async_trait]
impl DictRepository for PgStore {
    async fn list_dict_types(&self) -> anyhow::Result<Vec<DictType>> {
        let rows = sqlx::query_as::<_, DictTypeRow>(SQL_LIST_TYPES)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_enabled_dict_entries(&self) -> anyhow::Result<Vec<DictEntry>> {
        let rows = sqlx::query_as::<_, DictEntryRow>(SQL_LIST_ENABLED_ENTRIES)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_dict_type(&self, id: i64) -> anyhow::Result<Option<DictType>> {
        let row = sqlx::query_as::<_, DictTypeRow>(SQL_FIND_TYPE)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn find_dict_type_by_code(&self, code: &str) -> anyhow::Result<Option<DictType>> {
        let row = sqlx::query_as::<_, DictTypeRow>(SQL_FIND_TYPE_BY_CODE)
            .bind(code)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn create_dict_type(
        &self,
        code: &str,
        name: &str,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<DictType> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, DictTypeRow>(
            "WITH inserted AS (
                INSERT INTO sys_dict_type (id, code, name, status, remark)
                VALUES ($1, $2, $3, $4, $5)
                RETURNING *
             )
             SELECT id, code, name, status, remark, 0::bigint AS item_count, created_at, updated_at
             FROM inserted",
        )
        .bind(id)
        .bind(code)
        .bind(name)
        .bind(status)
        .bind(remark)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn update_dict_type(
        &self,
        id: i64,
        name: &str,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<Option<DictType>> {
        let row = sqlx::query_as::<_, DictTypeRow>(
            "WITH updated AS (
                UPDATE sys_dict_type
                SET name = $2, status = $3, remark = $4, updated_at = now()
                WHERE id = $1
                RETURNING *
             )
             SELECT u.id, u.code, u.name, u.status, u.remark,
                (SELECT COUNT(*) FROM sys_dict_item i WHERE i.type_id = u.id) AS item_count,
                u.created_at, u.updated_at
             FROM updated u",
        )
        .bind(id)
        .bind(name)
        .bind(status)
        .bind(remark)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn delete_dict_type(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM sys_dict_type WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn list_enabled_dict_items(&self, code: &str) -> anyhow::Result<Vec<DictItem>> {
        let rows = sqlx::query_as::<_, DictItemRow>(SQL_LIST_ENABLED_ITEMS)
            .bind(code)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_dict_items(&self, type_id: i64) -> anyhow::Result<Vec<DictItem>> {
        let rows = sqlx::query_as::<_, DictItemRow>(SQL_LIST_ITEMS)
            .bind(type_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn dict_item_value_exists(
        &self,
        type_id: i64,
        value: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM sys_dict_item
                WHERE type_id = $1 AND value = $2 AND ($3::bigint IS NULL OR id <> $3)
             )",
        )
        .bind(type_id)
        .bind(value)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn create_dict_item(
        &self,
        type_id: i64,
        label: &str,
        value: &str,
        sort: i32,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<DictItem> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, DictItemRow>(SQL_CREATE_ITEM)
            .bind(id)
            .bind(type_id)
            .bind(label)
            .bind(value)
            .bind(sort)
            .bind(status)
            .bind(remark)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.into())
    }

    async fn update_dict_item(
        &self,
        id: i64,
        label: &str,
        value: &str,
        sort: i32,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<Option<DictItem>> {
        let row = sqlx::query_as::<_, DictItemRow>(SQL_UPDATE_ITEM)
            .bind(id)
            .bind(label)
            .bind(value)
            .bind(sort)
            .bind(status)
            .bind(remark)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn delete_dict_item(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM sys_dict_item WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }
}
