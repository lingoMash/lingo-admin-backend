use axum::Json;
use serde_json::Value;

/// OpenAPI 契约：由 `src/openapi_spec.rs` 的路由表生成。
pub async fn spec() -> Json<Value> {
    Json(lingo_admin_backend::openapi_spec::document())
}
