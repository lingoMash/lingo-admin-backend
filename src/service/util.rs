//! 通用确定性工具：时间、计算、JSON、正则与编解码。
//!
//! 边界（规范 01）：纯函数，不触达仓储、网络与运行时；授权、参数校验与审计仍由工具网关完成。

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::{DateTime, FixedOffset, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::AppError;

/// 单次文本入参上限（字节）。
const MAX_INPUT_BYTES: usize = 256 * 1024;
/// 正则表达式长度上限（字符）。
const MAX_PATTERN_CHARS: usize = 512;
/// 正则提取单次返回上限。
const MAX_MATCHES: usize = 100;
/// 计算表达式长度上限（字符）。
const MAX_EXPR_CHARS: usize = 512;
/// 时区偏移上限（分钟）：UTC-12:00 至 UTC+14:00。
const MAX_OFFSET_MINUTES: i64 = 840;

/// 支持的操作清单：工具 schema 的枚举与实现共用同一来源。
pub const OPS: [&str; 15] = [
    "time.now",
    "time.to_millis",
    "time.format",
    "calc.eval",
    "json.pointer",
    "regex.extract",
    "regex.replace",
    "codec.base64_encode",
    "codec.base64_decode",
    "codec.url_encode",
    "codec.url_decode",
    "codec.hex_encode",
    "codec.hex_decode",
    "hash.sha256",
    "uuid.v4",
];

/// 执行一次确定性计算；`op` 决定其余参数字段。
pub fn compute(params: &Value) -> Result<Value, AppError> {
    let op = params
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", "缺少参数 op"))?;
    match op {
        "time.now" => time_now(params),
        "time.to_millis" => time_to_millis(params),
        "time.format" => time_format(params),
        "calc.eval" => calc_eval(params),
        "json.pointer" => json_pointer(params),
        "regex.extract" => regex_extract(params),
        "regex.replace" => regex_replace(params),
        "codec.base64_encode" => {
            Ok(json!({"result": BASE64.encode(input_text(params)?.as_bytes())}))
        }
        "codec.base64_decode" => codec_base64_decode(params),
        "codec.url_encode" => Ok(json!({"result": percent_encode(&input_text(params)?)})),
        "codec.url_decode" => codec_url_decode(params),
        "codec.hex_encode" => Ok(json!({"result": hex::encode(input_text(params)?.as_bytes())})),
        "codec.hex_decode" => codec_hex_decode(params),
        "hash.sha256" => Ok(json!({"result": sha256_hex(input_text(params)?.as_bytes())})),
        "uuid.v4" => uuid_v4(params),
        other => Err(AppError::bad_request(
            "common.invalid_param",
            format!("不支持的操作: {other}"),
        )),
    }
}

fn time_now(params: &Value) -> Result<Value, AppError> {
    let offset = offset_minutes(params)?;
    let at = Utc::now().with_timezone(&timezone(offset)?);
    Ok(json!({
        "millis": at.timestamp_millis(),
        "iso": at.to_rfc3339_opts(SecondsFormat::Millis, false),
        "offsetMinutes": offset,
    }))
}

fn time_to_millis(params: &Value) -> Result<Value, AppError> {
    let input = input_text(params)?;
    let offset = offset_minutes(params)?;
    let millis = if let Ok(value) = input.trim().parse::<i64>() {
        value
    } else if let Ok(parsed) = DateTime::parse_from_rfc3339(input.trim()) {
        parsed.timestamp_millis()
    } else if let Ok(naive) = NaiveDateTime::parse_from_str(input.trim(), "%Y-%m-%d %H:%M:%S") {
        timezone(offset)?
            .from_local_datetime(&naive)
            .single()
            .ok_or_else(|| AppError::bad_request("common.invalid_param", "时间无法落位到指定时区"))?
            .timestamp_millis()
    } else {
        return Err(AppError::bad_request(
            "common.invalid_param",
            "时间格式不支持，请使用 RFC3339、YYYY-MM-DD HH:MM:SS 或毫秒时间戳",
        ));
    };
    Ok(json!({"millis": millis, "offsetMinutes": offset}))
}

fn time_format(params: &Value) -> Result<Value, AppError> {
    let millis = input_i64(params)?;
    let offset = offset_minutes(params)?;
    let format = params
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("%Y-%m-%d %H:%M:%S");
    let at = DateTime::<Utc>::from_timestamp_millis(millis)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", "毫秒时间戳超出可表示范围"))?
        .with_timezone(&timezone(offset)?);
    let mut text = String::new();
    write!(&mut text, "{}", at.format(format))
        .map_err(|_| AppError::bad_request("common.invalid_param", "时间格式串无效"))?;
    Ok(json!({"millis": millis, "text": text, "offsetMinutes": offset}))
}

fn calc_eval(params: &Value) -> Result<Value, AppError> {
    let expression = input_text(params)?;
    if expression.chars().count() > MAX_EXPR_CHARS {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("表达式不能超过 {MAX_EXPR_CHARS} 个字符"),
        ));
    }
    Ok(json!({"value": eval_expression(&expression)?}))
}

fn json_pointer(params: &Value) -> Result<Value, AppError> {
    let input = input_text(params)?;
    let pointer = params
        .get("pointer")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", "缺少参数 pointer"))?;
    let root: Value = serde_json::from_str(&input).map_err(|error| {
        AppError::bad_request(
            "common.invalid_param",
            format!("input 不是合法 JSON: {error}"),
        )
    })?;
    Ok(match root.pointer(pointer) {
        Some(value) => json!({"found": true, "value": value}),
        None => json!({"found": false, "value": null}),
    })
}

fn regex_extract(params: &Value) -> Result<Value, AppError> {
    let regex = build_regex(params)?;
    let input = input_text(params)?;
    let mut matches = Vec::new();
    let mut truncated = false;
    for caps in regex.captures_iter(&input) {
        if matches.len() >= MAX_MATCHES {
            truncated = true;
            break;
        }
        let text = caps.get(0).map(|item| item.as_str()).unwrap_or_default();
        let captured: Vec<Value> = caps
            .iter()
            .skip(1)
            .map(|item| match item {
                Some(item) => json!(item.as_str()),
                None => Value::Null,
            })
            .collect();
        matches.push(json!({"text": text, "groups": captured}));
    }
    Ok(json!({"matches": matches, "truncated": truncated}))
}

fn regex_replace(params: &Value) -> Result<Value, AppError> {
    let regex = build_regex(params)?;
    let input = input_text(params)?;
    let replacement = params
        .get("replacement")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let result = regex.replace_all(&input, replacement).to_string();
    if result.len() > MAX_INPUT_BYTES {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("替换结果不能超过 {} KB", MAX_INPUT_BYTES / 1024),
        ));
    }
    let count = regex.find_iter(&input).count();
    Ok(json!({"result": result, "count": count}))
}

fn codec_base64_decode(params: &Value) -> Result<Value, AppError> {
    let input = input_text(params)?;
    let bytes = BASE64.decode(input.trim()).map_err(|error| {
        AppError::bad_request("common.invalid_param", format!("base64 解码失败: {error}"))
    })?;
    Ok(json!({"result": decode_utf8(bytes)?}))
}

fn codec_url_decode(params: &Value) -> Result<Value, AppError> {
    Ok(json!({"result": percent_decode(&input_text(params)?)?}))
}

fn codec_hex_decode(params: &Value) -> Result<Value, AppError> {
    let input = input_text(params)?;
    let bytes = hex::decode(input.trim()).map_err(|error| {
        AppError::bad_request("common.invalid_param", format!("hex 解码失败: {error}"))
    })?;
    Ok(json!({"result": decode_utf8(bytes)?}))
}

fn uuid_v4(params: &Value) -> Result<Value, AppError> {
    let count = params.get("count").and_then(Value::as_i64).unwrap_or(1);
    if !(1..=100).contains(&count) {
        return Err(AppError::bad_request(
            "common.invalid_param",
            "count 取值范围为 1 到 100",
        ));
    }
    let values: Vec<String> = (0..count)
        .map(|_| uuid::Uuid::new_v4().to_string())
        .collect();
    Ok(json!({"values": values}))
}

fn input_text(params: &Value) -> Result<String, AppError> {
    let text = params
        .get("input")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("tool.missing_input", "缺少参数 input"))?;
    if text.len() > MAX_INPUT_BYTES {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("input 不能超过 {} KB", MAX_INPUT_BYTES / 1024),
        ));
    }
    Ok(text.to_string())
}

fn input_i64(params: &Value) -> Result<i64, AppError> {
    match params.get("input") {
        Some(Value::Number(number)) => number.as_i64().ok_or_else(|| {
            AppError::bad_request("tool.input_invalid", "input 必须是整数毫秒时间戳")
        }),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map_err(|_| AppError::bad_request("tool.input_invalid", "input 必须是整数毫秒时间戳")),
        _ => Err(AppError::bad_request(
            "tool.missing_input",
            "缺少参数 input",
        )),
    }
}

fn offset_minutes(params: &Value) -> Result<i32, AppError> {
    let value = params
        .get("offsetMinutes")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if value.abs() > MAX_OFFSET_MINUTES {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("offsetMinutes 必须在 -{MAX_OFFSET_MINUTES} 到 {MAX_OFFSET_MINUTES} 之间"),
        ));
    }
    Ok(value as i32)
}

fn timezone(offset_minutes: i32) -> Result<FixedOffset, AppError> {
    FixedOffset::east_opt(offset_minutes * 60)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", "时区偏移超出范围"))
}

fn build_regex(params: &Value) -> Result<Regex, AppError> {
    let pattern = params
        .get("pattern")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", "缺少参数 pattern"))?;
    if pattern.chars().count() > MAX_PATTERN_CHARS {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("pattern 不能超过 {MAX_PATTERN_CHARS} 个字符"),
        ));
    }
    regex::RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .build()
        .map_err(|error| {
            AppError::bad_request("common.invalid_param", format!("正则表达式无效: {error}"))
        })
}

fn decode_utf8(bytes: Vec<u8>) -> Result<String, AppError> {
    String::from_utf8(bytes)
        .map_err(|_| AppError::bad_request("common.invalid_param", "解码结果不是 UTF-8 文本"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// RFC 3986 百分号编码：保留 unreserved 字符，其余按字节大写十六进制转义。
fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 百分号解码：`+` 按查询串语义还原为空格，非法转义直接拒绝。
fn percent_decode(input: &str) -> Result<String, AppError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(AppError::bad_request(
                        "common.invalid_param",
                        "百分号转义不完整",
                    ));
                }
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).map_err(|_| {
                    AppError::bad_request("common.invalid_param", "百分号转义含非法字节")
                })?;
                let byte = u8::from_str_radix(hex, 16).map_err(|_| {
                    AppError::bad_request("common.invalid_param", "百分号转义不是十六进制")
                })?;
                out.push(byte);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    decode_utf8(out)
}

/// 计算表达式：只允许数字、括号与四则运算，不执行任意代码。
fn eval_expression(input: &str) -> Result<f64, AppError> {
    let mut parser = ExprParser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    let value = parser.expression()?;
    parser.skip_whitespace();
    if parser.pos != parser.bytes.len() {
        return Err(AppError::bad_request(
            "common.invalid_param",
            "表达式含无法识别的内容",
        ));
    }
    if !value.is_finite() {
        return Err(AppError::bad_request(
            "common.invalid_param",
            "计算结果不是有限数值",
        ));
    }
    Ok(value)
}

struct ExprParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl ExprParser<'_> {
    fn skip_whitespace(&mut self) {
        while matches!(
            self.bytes.get(self.pos).copied(),
            Some(b' ' | b'\t' | b'\r' | b'\n')
        ) {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_whitespace();
        self.bytes.get(self.pos).copied()
    }

    fn eat(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expression(&mut self) -> Result<f64, AppError> {
        let mut value = self.term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    value += self.term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    value -= self.term()?;
                }
                _ => return Ok(value),
            }
        }
    }

    fn term(&mut self) -> Result<f64, AppError> {
        let mut value = self.unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    value *= self.unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    value /= non_zero(self.unary()?)?;
                }
                Some(b'%') => {
                    self.pos += 1;
                    value %= non_zero(self.unary()?)?;
                }
                _ => return Ok(value),
            }
        }
    }

    fn unary(&mut self) -> Result<f64, AppError> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.unary()?)
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<f64, AppError> {
        let base = self.primary()?;
        if self.eat(b'^') {
            Ok(base.powf(self.unary()?))
        } else {
            Ok(base)
        }
    }

    fn primary(&mut self) -> Result<f64, AppError> {
        if self.eat(b'(') {
            let value = self.expression()?;
            if !self.eat(b')') {
                return Err(AppError::bad_request("common.invalid_param", "括号不匹配"));
            }
            return Ok(value);
        }
        self.number()
    }

    fn number(&mut self) -> Result<f64, AppError> {
        self.skip_whitespace();
        let start = self.pos;
        while let Some(&byte) = self.bytes.get(self.pos) {
            let exponent_sign = matches!(byte, b'+' | b'-')
                && self.pos > start
                && matches!(self.bytes.get(self.pos - 1).copied(), Some(b'e' | b'E'));
            if byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E') || exponent_sign {
                self.pos += 1;
            } else {
                break;
            }
        }
        if start == self.pos {
            return Err(AppError::bad_request(
                "common.invalid_param",
                "表达式缺少数字",
            ));
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| AppError::bad_request("common.invalid_param", "表达式含非法字节"))?;
        text.parse::<f64>().map_err(|_| {
            AppError::bad_request("common.invalid_param", format!("无法解析数字: {text}"))
        })
    }
}

fn non_zero(value: f64) -> Result<f64, AppError> {
    if value == 0.0 {
        Err(AppError::bad_request(
            "common.invalid_param",
            "除数不能为零",
        ))
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(params: Value) -> Result<Value, AppError> {
        compute(&params)
    }

    #[test]
    fn calc_respects_precedence_and_associativity() {
        let cases = [
            ("1 + 2 * 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("-2 ^ 2", -4.0),
            ("10 % 3", 1.0),
            ("1.5e2 / 3", 50.0),
        ];
        for (expression, expected) in cases {
            let value = call(json!({"op": "calc.eval", "input": expression})).unwrap();
            assert_eq!(value["value"].as_f64().unwrap(), expected, "{expression}");
        }
    }

    #[test]
    fn calc_rejects_invalid_expression() {
        for expression in ["1 / 0", "1 +", "(1 + 2", "2 + abc", "1e999"] {
            assert!(
                call(json!({"op": "calc.eval", "input": expression})).is_err(),
                "{expression} 必须被拒绝"
            );
        }
    }

    #[test]
    fn regex_extract_and_replace() {
        let extracted = call(json!({
            "op": "regex.extract",
            "pattern": "(\\d+)-(\\d+)",
            "input": "a 12-34 b 56-78"
        }))
        .unwrap();
        let matches = extracted["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0]["text"], "12-34");
        assert_eq!(matches[0]["groups"][0], "12");
        assert_eq!(matches[1]["groups"][1], "78");
        assert_eq!(extracted["truncated"], false);

        let replaced = call(json!({
            "op": "regex.replace",
            "pattern": "\\d+",
            "input": "a1b22",
            "replacement": "#"
        }))
        .unwrap();
        assert_eq!(replaced["result"], "a#b#");
        assert_eq!(replaced["count"], 2);

        assert!(
            call(json!({"op": "regex.extract", "pattern": "(", "input": "x"})).is_err(),
            "非法正则必须被拒绝"
        );
    }

    #[test]
    fn codecs_round_trip() {
        let encoded = call(json!({"op": "codec.base64_encode", "input": "你好"})).unwrap();
        assert_eq!(encoded["result"], "5L2g5aW9");
        let decoded = call(json!({"op": "codec.base64_decode", "input": "5L2g5aW9"})).unwrap();
        assert_eq!(decoded["result"], "你好");

        let url = call(json!({"op": "codec.url_encode", "input": "a b/c?"})).unwrap();
        assert_eq!(url["result"], "a%20b%2Fc%3F");
        let back = call(json!({"op": "codec.url_decode", "input": "a%20b%2Fc%3F"})).unwrap();
        assert_eq!(back["result"], "a b/c?");

        let hexed = call(json!({"op": "codec.hex_encode", "input": "ab"})).unwrap();
        assert_eq!(hexed["result"], "6162");
        let unhexed = call(json!({"op": "codec.hex_decode", "input": "6162"})).unwrap();
        assert_eq!(unhexed["result"], "ab");

        assert!(call(json!({"op": "codec.hex_decode", "input": "zz"})).is_err());
        assert!(call(json!({"op": "codec.url_decode", "input": "%E4"})).is_err());
    }

    #[test]
    fn json_pointer_reads_nested_value() {
        let found = call(json!({
            "op": "json.pointer",
            "input": "{\"a\":{\"b\":[1,2]}}",
            "pointer": "/a/b/1"
        }))
        .unwrap();
        assert_eq!(found["found"], true);
        assert_eq!(found["value"], 2);

        let missing = call(json!({
            "op": "json.pointer",
            "input": "{\"a\":1}",
            "pointer": "/a/c"
        }))
        .unwrap();
        assert_eq!(missing["found"], false);

        assert!(call(json!({"op": "json.pointer", "input": "not json", "pointer": ""})).is_err());
    }

    #[test]
    fn time_ops_use_millis() {
        let parsed = call(json!({
            "op": "time.to_millis",
            "input": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        assert_eq!(parsed["millis"], 1_767_225_600_000i64);

        let local = call(json!({
            "op": "time.to_millis",
            "input": "2026-01-01 08:00:00",
            "offsetMinutes": 480
        }))
        .unwrap();
        assert_eq!(local["millis"], 1_767_225_600_000i64);

        let formatted = call(json!({
            "op": "time.format",
            "input": 1_767_225_600_000i64,
            "offsetMinutes": 480
        }))
        .unwrap();
        assert_eq!(formatted["text"], "2026-01-01 08:00:00");

        let now = call(json!({"op": "time.now"})).unwrap();
        assert!(now["millis"].as_i64().unwrap() > 0);
        assert!(now["iso"].as_str().unwrap().contains('T'));
    }

    #[test]
    fn hash_and_uuid() {
        let digest = call(json!({"op": "hash.sha256", "input": "abc"})).unwrap();
        assert_eq!(
            digest["result"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let ids = call(json!({"op": "uuid.v4", "count": 3})).unwrap();
        assert_eq!(ids["values"].as_array().unwrap().len(), 3);
        assert!(call(json!({"op": "uuid.v4", "count": 0})).is_err());
    }

    #[test]
    fn rejects_unknown_op_and_oversized_input() {
        assert!(call(json!({"op": "no.such"})).is_err());
        assert!(call(json!({"op": "calc.eval"})).is_err());
        let oversized = "a".repeat(MAX_INPUT_BYTES + 1);
        assert!(call(json!({"op": "hash.sha256", "input": oversized})).is_err());
    }
}
