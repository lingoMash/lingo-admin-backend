use serde::de::Error;
use serde::{Deserialize, Deserializer};

/// 雪花 id 在 JSON 中以字符串输出，避免 JavaScript 大整数精度丢失。
pub fn id_text(id: i64) -> String {
    id.to_string()
}

/// 可选雪花 id 的字符串化；None 保持 None。
pub fn opt_id_text(id: Option<i64>) -> Option<String> {
    id.map(id_text)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum IdValue {
    Number(i64),
    Text(String),
}

/// 入参兼容数字与数字字符串；前端按字符串提交时无需额外转换。
pub fn deserialize_id<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    match IdValue::deserialize(deserializer)? {
        IdValue::Number(value) => Ok(value),
        IdValue::Text(value) => value
            .parse::<i64>()
            .map_err(|_| D::Error::custom("id 必须是数字或数字字符串")),
    }
}

/// 可选 id 入参：缺省、null、空字符串都视为 None，数字与数字字符串都接受。
pub fn deserialize_opt_id<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<IdValue>::deserialize(deserializer)? {
        None => Ok(None),
        Some(IdValue::Number(value)) => Ok(Some(value)),
        Some(IdValue::Text(value)) if value.trim().is_empty() => Ok(None),
        Some(IdValue::Text(value)) => value
            .parse::<i64>()
            .map(Some)
            .map_err(|_| D::Error::custom("id 必须是数字或数字字符串")),
    }
}

/// id 数组入参：元素兼容数字与数字字符串（前端雪花 id 统一按字符串传输）。
pub fn deserialize_ids<'de, D>(deserializer: D) -> Result<Vec<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let values = Vec::<IdValue>::deserialize(deserializer)?;
    values
        .into_iter()
        .map(|value| match value {
            IdValue::Number(value) => Ok(value),
            IdValue::Text(value) => value
                .parse::<i64>()
                .map_err(|_| D::Error::custom("id 必须是数字或数字字符串")),
        })
        .collect()
}

/// 可选 id 数组：缺省与 null 视为 None，空数组视为 Some(空)。
pub fn deserialize_opt_ids<'de, D>(deserializer: D) -> Result<Option<Vec<i64>>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<Vec<IdValue>>::deserialize(deserializer)? {
        None => Ok(None),
        Some(values) => values
            .into_iter()
            .map(|value| match value {
                IdValue::Number(value) => Ok(value),
                IdValue::Text(value) => value
                    .parse::<i64>()
                    .map_err(|_| D::Error::custom("id 必须是数字或数字字符串")),
            })
            .collect::<Result<Vec<_>, D::Error>>()
            .map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Required {
        #[serde(deserialize_with = "deserialize_id")]
        id: i64,
    }

    #[derive(Deserialize)]
    struct Optional {
        #[serde(default, deserialize_with = "deserialize_opt_id")]
        id: Option<i64>,
    }

    #[derive(Deserialize)]
    struct IdList {
        #[serde(default, deserialize_with = "deserialize_ids")]
        ids: Vec<i64>,
    }

    #[derive(Deserialize)]
    struct OptIdList {
        #[serde(default, deserialize_with = "deserialize_opt_ids")]
        ids: Option<Vec<i64>>,
    }

    #[test]
    fn accepts_number_and_text() {
        let from_number: Required = serde_json::from_str(r#"{"id":42}"#).unwrap();
        let from_text: Required = serde_json::from_str(r#"{"id":"42"}"#).unwrap();
        assert_eq!(from_number.id, 42);
        assert_eq!(from_text.id, 42);
    }

    #[test]
    fn optional_accepts_missing_null_empty_and_text() {
        let missing: Optional = serde_json::from_str("{}").unwrap();
        let null: Optional = serde_json::from_str(r#"{"id":null}"#).unwrap();
        let empty: Optional = serde_json::from_str(r#"{"id":""}"#).unwrap();
        let text: Optional = serde_json::from_str(r#"{"id":"42"}"#).unwrap();
        assert_eq!(missing.id, None);
        assert_eq!(null.id, None);
        assert_eq!(empty.id, None);
        assert_eq!(text.id, Some(42));
    }

    #[test]
    fn id_arrays_accept_mixed_number_and_text() {
        let values: IdList = serde_json::from_str(r#"{"ids":[1,"2","3"]}"#).unwrap();
        assert_eq!(values.ids, vec![1, 2, 3]);

        let missing: IdList = serde_json::from_str("{}").unwrap();
        assert!(missing.ids.is_empty());
    }

    #[test]
    fn optional_id_arrays_distinguish_none_from_empty() {
        let missing: OptIdList = serde_json::from_str("{}").unwrap();
        let null: OptIdList = serde_json::from_str(r#"{"ids":null}"#).unwrap();
        let empty: OptIdList = serde_json::from_str(r#"{"ids":[]}"#).unwrap();
        let values: OptIdList = serde_json::from_str(r#"{"ids":["7",8]}"#).unwrap();
        assert_eq!(missing.ids, None);
        assert_eq!(null.ids, None);
        assert_eq!(empty.ids, Some(Vec::new()));
        assert_eq!(values.ids, Some(vec![7, 8]));
    }

    #[test]
    fn rejects_invalid_text() {
        assert!(serde_json::from_str::<Required>(r#"{"id":"abc"}"#).is_err());
        assert!(serde_json::from_str::<IdList>(r#"{"ids":["abc"]}"#).is_err());
    }
}
