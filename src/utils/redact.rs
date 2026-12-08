//! JSON 脱敏与截断：日志、审计与工具入参共用。
//!
//! 只依赖 serde_json 与标准库，保持 `utils` 的边界约束。

use serde_json::{Value, json};

/// 敏感字段标记：键名小写后包含任一标记即整体替换为 `***`。
const SENSITIVE_MARKERS: [&str; 3] = ["password", "token", "secret"];

/// 递归脱敏：对象键名命中敏感标记时丢弃原值。
pub fn mask_sensitive(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if is_sensitive_key(key) {
                    *child = Value::String("***".to_string());
                } else {
                    mask_sensitive(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(mask_sensitive),
        _ => {}
    }
}

/// 序列化长度超过 `max_chars` 时只保留截断标记，避免日志 / 审计表膨胀。
pub fn bounded_json(value: &Value, max_chars: usize) -> Value {
    match serde_json::to_string(value) {
        Ok(text) if text.chars().count() <= max_chars => value.clone(),
        Ok(text) => json!({ "_truncated": true, "_chars": text.chars().count() }),
        Err(_) => json!({ "_invalid": true }),
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SENSITIVE_MARKERS.iter().any(|marker| key.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_password_token_and_secret_fields() {
        let mut value = json!({
            "userName": "admin",
            "password": "admin123",
            "refreshToken": "jwt",
            "nested": { "secretKey": "s3cr3t", "keep": "ok" },
            "list": [{ "oldPassword": "old" }],
        });
        mask_sensitive(&mut value);
        assert_eq!(value["userName"], "admin");
        assert_eq!(value["password"], "***");
        assert_eq!(value["refreshToken"], "***");
        assert_eq!(value["nested"]["secretKey"], "***");
        assert_eq!(value["nested"]["keep"], "ok");
        assert_eq!(value["list"][0]["oldPassword"], "***");
    }

    #[test]
    fn truncates_oversized_payloads() {
        let value = json!({ "content": "a".repeat(128) });
        assert_eq!(bounded_json(&value, 4096), value);

        let bounded = bounded_json(&value, 32);
        assert_eq!(bounded["_truncated"], true);
        assert!(bounded["_chars"].as_u64().unwrap_or_default() > 32);
    }
}
