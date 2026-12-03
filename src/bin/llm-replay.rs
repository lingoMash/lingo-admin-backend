//! LLM 记忆快照回放：按 run id 读取每次模型调用注入的记忆段，校验哈希并输出。
//!
//! 用法（在 `backend/` 下执行；`DATABASE_URL` 可由 `.env` 提供）：
//!
//! ```text
//! cargo run --bin llm-replay -- --run-id 123
//! ```
//!
//! 退出码：0 表示全部步骤校验通过；1 表示存在哈希不一致或数据不完整。

// MSVC 链接器会向 stdout 输出创建 .lib/.exp 的正常信息，不属代码告警。
#![allow(linker_messages)]

use std::env;

use anyhow::{Context, Result, bail};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let run_id = parse_run_id()?;
    let url = env::var("DATABASE_URL").context("未设置 DATABASE_URL（可写入 backend/.env）")?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;

    let rows: Vec<(i32, Option<String>, Option<Value>)> = sqlx::query_as(
        "SELECT seq, model, context_meta FROM llm_run_step \
         WHERE run_id = $1 AND kind = 'model_call' ORDER BY seq",
    )
    .bind(run_id)
    .fetch_all(&pool)
    .await?;
    if rows.is_empty() {
        bail!("run {run_id} 没有模型调用步骤");
    }

    println!("run {run_id}: {} 次模型调用", rows.len());
    let mut mismatched = 0usize;
    let mut missing = 0usize;
    let mut purged = 0usize;
    for (seq, model, meta) in rows {
        println!("\n[step {seq}] model={}", model.as_deref().unwrap_or("-"));
        let Some(meta) = meta else {
            println!("  无 context_meta，无法回放");
            missing = missing.saturating_add(1);
            continue;
        };
        let memory_present = meta
            .get("memoryPresent")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let snapshot_purged = meta
            .get("memorySnapshotPurged")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let ids = meta
            .get("memoryIds")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_i64)
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        // 快照按脱敏后正文入库：优先用 memorySnapshotHash 校验，兼容旧数据回退 memoryHash
        let hash = meta
            .get("memorySnapshotHash")
            .and_then(Value::as_str)
            .or_else(|| meta.get("memoryHash").and_then(Value::as_str));
        let snapshot = meta.get("memorySnapshot").and_then(Value::as_str);
        let prompt_version = meta
            .get("promptVersion")
            .and_then(Value::as_i64)
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string());
        let estimated = meta
            .get("estimatedTokens")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        let actual = meta
            .get("actualInputTokens")
            .and_then(Value::as_i64)
            .unwrap_or_default();

        println!(
            "  promptVersion={prompt_version} estimatedTokens={estimated} actualInputTokens={actual}"
        );
        println!("  memoryIds=[{ids}]");

        match (snapshot, hash) {
            (Some(block), Some(expected)) => {
                let actual_hash = stable_hash(block);
                let matched = actual_hash == expected;
                println!(
                    "  memoryHash={expected} 校验={}",
                    if matched { "一致" } else { "不一致" }
                );
                if !matched {
                    mismatched = mismatched.saturating_add(1);
                }
                println!("  记忆段：\n{block}");
            }
            (Some(block), None) => {
                println!("  快照缺少 memoryHash，无法校验：\n{block}");
                missing = missing.saturating_add(1);
            }
            (None, _) if snapshot_purged => {
                println!("  快照已按保留策略清理，无法回放");
                purged = purged.saturating_add(1);
            }
            (None, _) if memory_present => {
                println!("  本轮声明注入记忆，但缺少 memorySnapshot");
                missing = missing.saturating_add(1);
            }
            (None, _) => {
                println!("  本轮未注入记忆，无需回放");
            }
        }
    }

    if mismatched > 0 || missing > 0 {
        bail!("回放未通过：{mismatched} 个步骤哈希不一致，{missing} 个步骤缺少快照");
    }
    if purged > 0 {
        println!("\n回放校验通过；{purged} 个步骤的快照已按保留策略清理");
    } else {
        println!("\n回放校验通过");
    }
    Ok(())
}

/// 解析 `--run-id` / `-r` 参数。
fn parse_run_id() -> Result<i64> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--run-id" | "-r") => {
            let value = args.next().context("--run-id 缺少值")?;
            value.parse().context("run id 必须是整数")
        }
        Some("--help" | "-h") => {
            println!("用法：llm-replay --run-id <id>");
            std::process::exit(0);
        }
        Some(other) => bail!("未知参数：{other}\n用法：llm-replay --run-id <id>"),
        None => bail!("用法：llm-replay --run-id <id>"),
    }
}

/// 与 `infra::observability::stable_content_hash` 保持同一算法：SHA-256 前 16 位。
fn stable_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    hex::encode(digest)[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::stable_hash;

    #[test]
    fn stable_hash_is_deterministic_and_matches_length() {
        let block = "<memory_context>偏好中文</memory_context>";
        let hash = stable_hash(block);
        assert_eq!(hash.len(), 16);
        assert_eq!(hash, stable_hash(block));
        assert_ne!(
            hash,
            stable_hash("<memory_context>偏好英文</memory_context>")
        );
    }
}
