//! OpenAI 兼容嵌入客户端：知识库向量写入与查询共用。
//!
//! 边界：
//! - 只依赖 `[llm.embedding]` 与 `[llm]` 的端点 / 密钥配置，不感知知识库业务；
//! - 模型与维度在启动期固定，写入与查询必须一致，不做跨模型召回；
//! - 批量请求按固定大小切分，单片失败由调用方决定是否降级为关键词检索。

use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;

use crate::config::AppConfig;
use crate::domain::KbEmbedder;

/// 单次嵌入请求的文本条数上限：控制请求体大小与超时。
const EMBED_BATCH_SIZE: usize = 8;
/// 单次嵌入请求总超时。
const EMBED_TIMEOUT: Duration = Duration::from_secs(30);

/// OpenAI 兼容嵌入端点。
pub struct OpenAiEmbedder {
    client: reqwest::Client,
    /// 完整端点地址，形如 `https://host/v1/embeddings`
    endpoint: String,
    /// API Key；缺失时调用返回错误，由调用方降级
    api_key: Option<String>,
    model: String,
    dimension: usize,
}

impl OpenAiEmbedder {
    /// 由配置构造：端点与密钥留空时复用 `[llm]` 配置。
    pub fn from_config(config: &AppConfig) -> anyhow::Result<Self> {
        let embedding = &config.llm.embedding;
        let base = if embedding.base_url.trim().is_empty() {
            config.llm.base_url.trim()
        } else {
            embedding.base_url.trim()
        };
        if base.is_empty() {
            anyhow::bail!("llm.embedding 启用时必须配置 base_url（或复用 [llm] 的 base_url）");
        }
        let endpoint = format!("{}/embeddings", base.trim_end_matches('/'));
        let key_env = if embedding.api_key_env.trim().is_empty() {
            config.llm.api_key_env.trim()
        } else {
            embedding.api_key_env.trim()
        };
        let api_key = if key_env.is_empty() {
            None
        } else {
            std::env::var(key_env)
                .ok()
                .filter(|value| !value.is_empty())
        };
        if api_key.is_none() {
            tracing::warn!(
                env = key_env,
                "嵌入 API Key 环境变量未设置，向量写入与检索将降级为关键词"
            );
        }
        let model = embedding.model.trim().to_string();
        if model.is_empty() {
            anyhow::bail!("llm.embedding.model 不能为空");
        }
        let dimension = usize::try_from(embedding.dimension)
            .map_err(|_| anyhow::anyhow!("llm.embedding.dimension 超出范围"))?;
        let client = reqwest::Client::builder()
            .timeout(EMBED_TIMEOUT)
            .build()
            .map_err(|error| anyhow::anyhow!("构造嵌入 HTTP 客户端失败: {error}"))?;
        Ok(Self {
            client,
            endpoint,
            api_key,
            model,
            dimension,
        })
    }

    /// 单批请求：失败包含状态码与响应片段，便于日志定位。
    async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        let api_key = self
            .api_key
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("嵌入 API Key 未配置"))?;
        let response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(api_key)
            .json(&serde_json::json!({
                "model": self.model.as_str(),
                "input": texts,
            }))
            .send()
            .await
            .map_err(|error| anyhow::anyhow!("嵌入请求失败: {error}"))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| anyhow::anyhow!("读取嵌入响应失败: {error}"))?;
        if !status.is_success() {
            let preview: String = body.chars().take(300).collect();
            anyhow::bail!("嵌入接口返回 {status}: {preview}");
        }
        parse_embeddings(&body, texts.len(), self.dimension)
    }
}

#[async_trait]
impl KbEmbedder for OpenAiEmbedder {
    fn model(&self) -> &str {
        &self.model
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    async fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let mut vectors = Vec::with_capacity(texts.len());
        for batch in texts.chunks(EMBED_BATCH_SIZE) {
            vectors.extend(self.embed_batch(batch).await?);
        }
        Ok(vectors)
    }
}

/// 解析 OpenAI 兼容响应：按 `index` 排序并校验维度与条数。
fn parse_embeddings(
    body: &str,
    expected: usize,
    dimension: usize,
) -> anyhow::Result<Vec<Vec<f32>>> {
    #[derive(Deserialize)]
    struct Item {
        embedding: Vec<f32>,
        #[serde(default)]
        index: Option<usize>,
    }

    #[derive(Deserialize)]
    struct Response {
        data: Vec<Item>,
    }

    let mut response: Response =
        serde_json::from_str(body).map_err(|error| anyhow::anyhow!("嵌入响应解析失败: {error}"))?;
    if response.data.len() != expected {
        anyhow::bail!(
            "嵌入响应条数不匹配：期望 {expected}，实际 {}",
            response.data.len()
        );
    }
    if response.data.iter().all(|item| item.index.is_some()) {
        response.data.sort_by_key(|item| item.index);
    }
    let mut vectors = Vec::with_capacity(expected);
    for item in response.data {
        if item.embedding.len() != dimension {
            anyhow::bail!(
                "嵌入维度不匹配：期望 {dimension}，实际 {}",
                item.embedding.len()
            );
        }
        if item.embedding.iter().any(|value| !value.is_finite()) {
            anyhow::bail!("嵌入向量包含非法数值");
        }
        vectors.push(item.embedding);
    }
    Ok(vectors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders_embeddings() {
        let body = r#"{"data":[
            {"index":1,"embedding":[0.0,1.0]},
            {"index":0,"embedding":[1.0,0.0]}
        ]}"#;
        let vectors = parse_embeddings(body, 2, 2).unwrap();
        assert_eq!(vectors[0], vec![1.0, 0.0]);
        assert_eq!(vectors[1], vec![0.0, 1.0]);
    }

    #[test]
    fn rejects_dimension_and_count_mismatch() {
        let body = r#"{"data":[{"embedding":[0.0,1.0]}]}"#;
        assert!(parse_embeddings(body, 2, 2).is_err());
        assert!(parse_embeddings(body, 1, 3).is_err());
    }

    #[test]
    fn rejects_non_finite_values() {
        let body = r#"{"data":[{"embedding":[0.0,1.0]}]}"#;
        let broken = body.replace("1.0", "1e999");
        assert!(parse_embeddings(&broken, 1, 2).is_err());
    }

    #[tokio::test]
    #[ignore = "真实嵌入接口：需要 backend/.env 的 LLM_API_KEY"]
    async fn embedding_api_smoke() {
        dotenvy::dotenv().ok();
        let config = crate::config::AppConfig::load(None).unwrap();
        let embedder = OpenAiEmbedder::from_config(&config).unwrap();
        let vectors = embedder
            .embed(&["主板维修与电源检测".to_string()])
            .await
            .unwrap();
        assert_eq!(vectors.len(), 1);
        assert_eq!(vectors[0].len(), embedder.dimension());
    }
}
