use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPageQuery {
    page: Option<i64>,
    page_size: Option<i64>,
    user_name: Option<String>,
    status: Option<i16>,
}

/// 用户分页：GET /api/v1/system/users
pub async fn page(
    State(state): State<AppState>,
    Query(query): Query<UserPageQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(10).clamp(1, 100);
    let keyword = query.user_name.as_deref().filter(|s| !s.is_empty());

    let result = state
        .store
        .page(page, page_size, keyword, query.status)
        .await?;

    let list: Vec<Value> = result
        .list
        .into_iter()
        .map(|u| {
            json!({
                "id": u.id,
                "deptId": u.dept_id,
                "userName": u.user_name,
                "nickname": u.nickname,
                "avatar": u.avatar,
                "gender": u.gender,
                "email": u.email,
                "tel": u.tel,
                "status": u.status,
                "remark": u.remark,
                "createdAt": u.created_at.timestamp_millis(),
                "updatedAt": u.updated_at.timestamp_millis(),
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}
