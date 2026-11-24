//! 上传内容类型策略：只按二进制魔数识别可内联的栅格图片。
//!
//! 边界（规范 01）：纯函数，不依赖框架与业务模块；上传校验与存储驱动共用同一判定。

/// 上传内容被拒绝的固定文案：接口层直接返回给调用方。
const SVG_REJECTED: &str = "不允许上传 SVG 文件";
const IMAGE_INVALID: &str = "图片内容无效或格式不支持";

/// 按魔数识别栅格图片，返回规范 MIME；未识别返回 None。
///
/// 仅覆盖可安全内联展示的类型，SVG 等可执行内容永远不在其中。
pub fn detect_image_mime(content: &[u8]) -> Option<&'static str> {
    if content.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if content.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if content.len() >= 12 && &content[..4] == b"RIFF" && &content[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if content.starts_with(b"BM") {
        return Some("image/bmp");
    }
    None
}

/// 图片 MIME 是否允许内联展示：仅精确匹配已识别的栅格类型。
pub fn inline_image_mime(mime: Option<&str>) -> Option<&'static str> {
    let base = mime?.split(';').next()?.trim().to_ascii_lowercase();
    match base.as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "image/bmp" => Some("image/bmp"),
        _ => None,
    }
}

/// 内容或声明是否指向 SVG：扩展名、MIME 与内容开头三重判定。
pub fn looks_like_svg(name: &str, declared: Option<&str>, content: &[u8]) -> bool {
    let lower_name = name.to_ascii_lowercase();
    if lower_name.ends_with(".svg") || lower_name.ends_with(".svgz") {
        return true;
    }
    if declared.is_some_and(|value| value.to_ascii_lowercase().contains("svg")) {
        return true;
    }
    // 文本型 SVG 以 XML 声明或 <svg 开头；容忍 BOM、前后空白与 UTF-16 中的零字节
    let head = String::from_utf8_lossy(&content[..content.len().min(4096)])
        .replace('\0', "")
        .to_ascii_lowercase();
    let head = head
        .trim_start()
        .trim_start_matches('\u{feff}')
        .trim_start();
    head.starts_with('<') && head.contains("<svg")
}

/// 活动内容类型：浏览器可直接渲染并执行脚本的类型及其推导类型。
pub fn is_active_mime(mime: &str) -> bool {
    let base = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    base == "text/html"
        || base == "application/xhtml+xml"
        || base == "text/xml"
        || base == "application/xml"
        || base.ends_with("+xml")
        || base.contains("javascript")
        || base.contains("ecmascript")
}

/// 清洗声明 MIME：非法或活动类型回落到八位字节流，避免原样写入响应头或对象元数据。
pub fn sanitize_mime(declared: Option<&str>) -> String {
    let value = declared.map(str::trim).unwrap_or_default();
    let invalid = value.is_empty()
        || value.len() > 255
        || !value.is_ascii()
        || value.chars().any(char::is_control);
    if invalid || is_active_mime(value) {
        return "application/octet-stream".to_string();
    }
    value.to_string()
}

/// 上传内容类型归一：拒绝 SVG，图片以魔数为准，其余按清洗后的声明类型落库。
pub fn upload_mime(
    name: &str,
    declared: Option<&str>,
    content: &[u8],
) -> Result<String, &'static str> {
    if looks_like_svg(name, declared, content) {
        return Err(SVG_REJECTED);
    }
    if let Some(mime) = detect_image_mime(content) {
        return Ok(mime.to_string());
    }
    // 声明为图片却不含可识别的图片魔数：拒绝，避免伪装成图片的任意内容入库
    if declared.is_some_and(|value| {
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .starts_with("image/")
    }) {
        return Err(IMAGE_INVALID);
    }
    Ok(sanitize_mime(declared))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0];
    const GIF: &[u8] = b"GIF89a....";
    const WEBP: &[u8] = b"RIFF\x00\x00\x00\x00WEBPVP8 ";
    const BMP: &[u8] = b"BM\x00\x00\x00\x00";

    #[test]
    fn detects_raster_signatures_only() {
        let cases: [(&[u8], Option<&str>); 5] = [
            (PNG, Some("image/png")),
            (JPEG, Some("image/jpeg")),
            (GIF, Some("image/gif")),
            (WEBP, Some("image/webp")),
            (BMP, Some("image/bmp")),
        ];
        for (content, expected) in cases {
            assert_eq!(detect_image_mime(content), expected);
        }
        assert_eq!(detect_image_mime(b"plain text"), None);
        assert_eq!(
            detect_image_mime(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
            None
        );
    }

    #[test]
    fn rejects_svg_by_extension_mime_or_markup() {
        let svg = b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"/>";
        assert!(looks_like_svg("avatar.svg", None, b"any"));
        assert!(looks_like_svg("avatar.svgz", None, b"any"));
        assert!(looks_like_svg("avatar", Some("image/svg+xml"), b"any"));
        assert!(looks_like_svg("avatar.png", Some("image/png"), svg));
        assert!(looks_like_svg(
            "avatar.bin",
            None,
            b"  \xEF\xBB\xBF<svg></svg>"
        ));
        assert!(!looks_like_svg("avatar.png", Some("image/png"), PNG));
        assert!(!looks_like_svg(
            "note.txt",
            Some("text/plain"),
            b"<div>hi</div>"
        ));
    }

    #[test]
    fn normalizes_upload_mime() {
        assert_eq!(
            upload_mime("a.png", Some("image/png"), PNG),
            Ok("image/png".into())
        );
        assert_eq!(
            upload_mime("a.jpg", Some("image/jpeg"), PNG),
            Ok("image/png".into()),
            "图片类型以实际字节为准"
        );
        assert_eq!(
            upload_mime("a.svg", Some("image/png"), PNG),
            Err(SVG_REJECTED)
        );
        assert_eq!(
            upload_mime("a.bin", None, b"<svg></svg>"),
            Err(SVG_REJECTED)
        );
        assert_eq!(
            upload_mime("a.png", Some("image/png"), b"<html></html>"),
            Err(IMAGE_INVALID),
            "伪装成图片的非图片内容必须拒绝"
        );
        assert_eq!(
            upload_mime("a.pdf", Some("application/pdf"), b"%PDF-1.7"),
            Ok("application/pdf".into())
        );
        assert_eq!(
            upload_mime("a.html", Some("text/html"), b"<html></html>"),
            Ok("application/octet-stream".into()),
            "活动内容类型回落为八位字节流"
        );
        assert_eq!(
            upload_mime("a.xml", Some("application/atom+xml"), b"<feed/>"),
            Ok("application/octet-stream".into())
        );
    }

    #[test]
    fn inline_allowlist_is_exact() {
        assert_eq!(
            inline_image_mime(Some("image/png; charset=binary")),
            Some("image/png")
        );
        assert_eq!(inline_image_mime(Some("IMAGE/JPEG")), Some("image/jpeg"));
        assert_eq!(inline_image_mime(Some("image/svg+xml")), None);
        assert_eq!(inline_image_mime(Some("text/html")), None);
        assert_eq!(inline_image_mime(None), None);
    }
}
