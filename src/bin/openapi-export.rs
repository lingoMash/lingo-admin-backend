//! 导出 OpenAPI 契约到本仓根目录的 `openapi.json`，供前端生成类型与 CI 漂移校验。

fn main() -> anyhow::Result<()> {
    let document = lingo_admin_backend::openapi_spec::document();
    let content = serde_json::to_string_pretty(&document)?;
    let path = std::path::Path::new("openapi.json");
    std::fs::write(path, format!("{content}\n"))?;
    println!("已生成 {}", path.display());
    Ok(())
}
