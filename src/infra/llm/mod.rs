//! 模型调用的基础设施实现。
//!
//! 提供方差异只出现在本模块；业务层只依赖 `domain::llm::ChatModel`。

mod embedding;

pub use embedding::OpenAiEmbedder;

#[cfg(feature = "llm-genai")]
mod genai_adapter;

#[cfg(feature = "llm-genai")]
pub use genai_adapter::GenaiModel;
