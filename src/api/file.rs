use axum::{
    Extension, Json,
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, header},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::FilePageQuery;
use crate::error::AppError;
use crate::service::file::{FileDraft, FileService, file_json, file_page_json};
use crate::state::AppState;
use crate::utils::response::ApiResponse;

/// 文件分页查询条件。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileListParams {
    page: Option<i64>,
    page_size: Option<i64>,
    /// 文件名模糊匹配
    keyword: Option<String>,
    storage_id: Option<i64>,
    mime: Option<String>,
}

/// 文件分页：GET /api/v1/system/files
pub async fn page(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<FileListParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let query = FilePageQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: params.page_size.unwrap_or(10).clamp(1, 100),
        keyword: params
            .keyword
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        storage_id: params.storage_id,
        mime: params
            .mime
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
    };
    let (total, views) = service(&state).page(&caller, query).await?;
    Ok(Json(ApiResponse::ok(file_page_json(total, &views))))
}

/// 文件上传：POST /api/v1/system/files（multipart：file / storageId）
pub async fn upload(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let files = service(&state);

    // 入口层粗粒度闸门：按 Content-Length 提前拒绝明显超限的请求；
    // 读取完成后服务层再按全局设置精确校验（双层闸门）。
    let limit = files.upload_limit_bytes().await?;
    if let Some(length) = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        && length > (limit as u64).saturating_add(1024 * 1024)
    {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("文件大小不能超过 {} MB", limit / (1024 * 1024)),
        ));
    }

    let mut name = String::new();
    let mut mime = None;
    let mut content = None;
    let mut storage_id = None;

    while let Some(field) = multipart.next_field().await.map_err(|error| {
        AppError::bad_request("common.invalid_param", format!("解析上传内容失败: {error}"))
    })? {
        match field.name() {
            Some("file") => {
                name = field.file_name().unwrap_or("未命名文件").to_string();
                mime = field.content_type().map(str::to_string);
                content = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|error| {
                            AppError::bad_request(
                                "common.invalid_param",
                                format!("读取上传文件失败: {error}"),
                            )
                        })?
                        .to_vec(),
                );
            }
            Some("storageId") => {
                let text = field.text().await.map_err(|error| {
                    AppError::bad_request(
                        "common.invalid_param",
                        format!("读取存储连接失败: {error}"),
                    )
                })?;
                let text = text.trim();
                if !text.is_empty() {
                    storage_id = Some(text.parse::<i64>().map_err(|_| {
                        AppError::bad_request("storage.id_invalid", "storageId 必须是雪花 id")
                    })?);
                }
            }
            _ => {}
        }
    }

    let content = content
        .ok_or_else(|| AppError::bad_request("file.missing_field", "缺少上传文件字段 file"))?;
    let view = files
        .upload(
            &caller,
            &FileDraft {
                name,
                mime,
                content,
                storage_id,
            },
        )
        .await?;
    Ok(Json(ApiResponse::ok(file_json(&view))))
}

/// 删除文件：DELETE /api/v1/system/files/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state).delete(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 本地存储下载的签名参数。
#[derive(Debug, Deserialize)]
pub struct ContentParams {
    /// 失效时间（秒级时间戳）
    expires: i64,
    signature: String,
}

/// 本地存储预签名下载：GET /api/v1/files/{id}/content
///
/// 该路由不经过登录守卫，凭签名与有效期访问；S3 连接不走此路由。
/// 只有魔数已确认的栅格图片按原类型内联展示，其余内容一律强制下载，
/// 避免上传内容在站点源下被浏览器渲染执行。
pub async fn content(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(params): Query<ContentParams>,
) -> Result<Response, AppError> {
    let files = service(&state);
    files.verify_local_url(id, params.expires, &params.signature)?;
    let (record, bytes) = files.content(id).await?;

    // 类型白名单：历史数据中的 SVG / HTML 等同样回落为八位字节流并强制下载
    let inline_image = crate::utils::mime::inline_image_mime(record.mime.as_deref());
    let content_type = inline_image.unwrap_or("application/octet-stream");
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if inline_image.is_some() {
            "inline"
        } else {
            "attachment"
        },
        encode_filename(&record.name)
    );

    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        content_type
            .parse()
            .unwrap_or_else(|_| "application/octet-stream".parse().unwrap()),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        disposition
            .parse()
            .unwrap_or_else(|_| "attachment".parse().unwrap()),
    );
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    Ok(response)
}

/// 构造文件服务，注入仓储与存储策略。
pub(crate) fn service(state: &AppState) -> FileService<'_> {
    FileService::new(
        state.repos.files.as_ref(),
        state.repos.storages.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.file_refs.as_ref(),
        state.storage_policy.as_ref(),
    )
}

/// RFC 5987 filename* 编码：非保留字符原样输出，其余按 UTF-8 百分号编码。
fn encode_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_filename_for_content_disposition() {
        assert_eq!(
            encode_filename("报告 v1.pdf"),
            "%E6%8A%A5%E5%91%8A%20v1.pdf"
        );
        assert_eq!(encode_filename("plain.txt"), "plain.txt");
    }
}
