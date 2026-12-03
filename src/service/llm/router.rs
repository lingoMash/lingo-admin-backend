//! 多模型路由：按 `request.model` 选择模型，建连失败时沿降级链切换。
//!
//! 只负责选择与降级，不改变请求内容；实际使用的模型名写回 `ChatEvent::End`，
//! 供 runner 记录 step 并按模型单价计费。流式读取开始后不再降级，避免重复内容。

// 未编译 llm-genai 时装配根不会构造路由入口；契约与单测仍保留。
#![cfg_attr(not(feature = "llm-genai"), allow(dead_code))]

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use futures_util::StreamExt;

use crate::domain::llm::{
    ChatEvent, ChatEventStream, ChatModel, ChatRequest, ModelCatalog, ModelError, ModelErrorKind,
};

/// 组合式模型入口：内部持有多套适配器，按清单路由。
pub struct RouterModel {
    catalog: Arc<ModelCatalog>,
    models: HashMap<String, Arc<dyn ChatModel>>,
    default_provider: String,
}

impl RouterModel {
    /// 构造路由入口；`models` 的键须与清单中的模型名一致。
    pub fn new(catalog: Arc<ModelCatalog>, models: HashMap<String, Arc<dyn ChatModel>>) -> Self {
        let default_provider = models
            .get(catalog.default_model())
            .map(|model| model.provider().to_string())
            .unwrap_or_else(|| "router".to_string());
        Self {
            catalog,
            models,
            default_provider,
        }
    }
}

#[async_trait]
impl ChatModel for RouterModel {
    async fn stream(&self, request: ChatRequest) -> Result<ChatEventStream, ModelError> {
        let primary = self
            .catalog
            .resolve(request.model.as_deref())
            .map_err(|message| ModelError::new(ModelErrorKind::InvalidRequest, message))?;
        let chain = self.catalog.chain(&primary.name);
        let total = chain.len();
        let mut last_error = None;

        for (index, spec) in chain.into_iter().enumerate() {
            let Some(model) = self.models.get(&spec.name) else {
                tracing::warn!(model = %spec.name, "模型清单条目缺少适配器，跳过");
                continue;
            };
            let mut attempt = request.clone();
            attempt.model = Some(spec.name.clone());
            match model.stream(attempt).await {
                Ok(stream) => return Ok(stamp_model(stream, spec.name.clone())),
                Err(error) => {
                    // 仅建连阶段的可重试错误切换下一个模型；其余错误直接上抛
                    if error.kind.is_retryable() && index + 1 < total {
                        tracing::warn!(
                            model = %spec.name,
                            kind = ?error.kind,
                            "模型建连失败，切换降级模型"
                        );
                        last_error = Some(error);
                        continue;
                    }
                    return Err(error);
                }
            }
        }

        Err(last_error
            .unwrap_or_else(|| ModelError::new(ModelErrorKind::InvalidRequest, "没有可用的模型")))
    }

    fn provider(&self) -> &str {
        &self.default_provider
    }

    fn model(&self) -> &str {
        self.catalog.default_model()
    }
}

/// 把实际模型名写回结束事件：降级后 runner 仍能按模型计费与记录。
fn stamp_model(stream: ChatEventStream, model: String) -> ChatEventStream {
    Box::pin(stream.map(move |item| {
        item.map(|event| match event {
            ChatEvent::End {
                usage,
                finish_reason,
                content,
                reasoning,
                ..
            } => ChatEvent::End {
                model: Some(model.clone()),
                usage,
                finish_reason,
                content,
                reasoning,
            },
            other => other,
        })
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures_util::stream;

    use super::*;
    use crate::domain::llm::{ModelSpec, collect};

    /// 记录调用次数并按预设结果返回的桩模型。
    struct RecordingModel {
        model: String,
        fail: Option<ModelErrorKind>,
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl ChatModel for RecordingModel {
        async fn stream(&self, _request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(kind) = self.fail {
                return Err(ModelError::new(kind, "boom"));
            }
            Ok(Box::pin(stream::iter(vec![Ok(ChatEvent::End {
                model: None,
                usage: Default::default(),
                finish_reason: Some("stop".to_string()),
                content: Some("ok".to_string()),
                reasoning: None,
            })])))
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            &self.model
        }
    }

    fn spec(name: &str, order: i32, enabled: bool) -> ModelSpec {
        ModelSpec {
            name: name.to_string(),
            provider: String::new(),
            base_url: String::new(),
            api_key_env: String::new(),
            price_input_micros: 0,
            price_output_micros: 0,
            fallback_order: order,
            enabled,
        }
    }

    fn router(
        default: &str,
        specs: Vec<ModelSpec>,
        models: Vec<(&str, Option<ModelErrorKind>, Arc<AtomicUsize>)>,
    ) -> RouterModel {
        let catalog = Arc::new(ModelCatalog::new(default, specs));
        let models = models
            .into_iter()
            .map(|(name, fail, calls)| {
                let model: Arc<dyn ChatModel> = Arc::new(RecordingModel {
                    model: name.to_string(),
                    fail,
                    calls,
                });
                (name.to_string(), model)
            })
            .collect();
        RouterModel::new(catalog, models)
    }

    fn request(model: Option<&str>) -> ChatRequest {
        ChatRequest {
            model: model.map(str::to_string),
            ..ChatRequest::default()
        }
    }

    #[tokio::test]
    async fn unknown_model_is_rejected() {
        let calls = Arc::new(AtomicUsize::new(0));
        let router = router(
            "primary",
            vec![spec("primary", 0, true)],
            vec![("primary", None, calls)],
        );
        let error = router
            .stream(request(Some("missing")))
            .await
            .err()
            .expect("未知模型应失败");
        assert_eq!(error.kind, ModelErrorKind::InvalidRequest);
        assert!(error.message.contains("未注册"));
    }

    #[tokio::test]
    async fn default_model_is_used_and_stamped() {
        let calls = Arc::new(AtomicUsize::new(0));
        let router = router(
            "primary",
            vec![spec("primary", 0, true)],
            vec![("primary", None, calls.clone())],
        );
        let completion = collect(router.stream(request(None)).await.unwrap())
            .await
            .unwrap();
        assert_eq!(completion.content, "ok");
        assert_eq!(completion.model.as_deref(), Some("primary"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn explicit_model_overrides_default() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let secondary_calls = Arc::new(AtomicUsize::new(0));
        let router = router(
            "primary",
            vec![spec("primary", 0, true), spec("secondary", 1, true)],
            vec![
                ("primary", None, primary_calls.clone()),
                ("secondary", None, secondary_calls.clone()),
            ],
        );
        let completion = collect(router.stream(request(Some("secondary"))).await.unwrap())
            .await
            .unwrap();
        assert_eq!(completion.model.as_deref(), Some("secondary"));
        assert_eq!(primary_calls.load(Ordering::SeqCst), 0);
        assert_eq!(secondary_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn retryable_connect_error_falls_back_to_next_model() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let secondary_calls = Arc::new(AtomicUsize::new(0));
        let router = router(
            "primary",
            vec![spec("primary", 0, true), spec("secondary", 1, true)],
            vec![
                (
                    "primary",
                    Some(ModelErrorKind::Upstream),
                    primary_calls.clone(),
                ),
                ("secondary", None, secondary_calls.clone()),
            ],
        );
        let completion = collect(router.stream(request(None)).await.unwrap())
            .await
            .unwrap();
        assert_eq!(completion.content, "ok");
        assert_eq!(completion.model.as_deref(), Some("secondary"));
        assert_eq!(primary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(secondary_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn non_retryable_error_does_not_fall_back() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let secondary_calls = Arc::new(AtomicUsize::new(0));
        let router = router(
            "primary",
            vec![spec("primary", 0, true), spec("secondary", 1, true)],
            vec![
                ("primary", Some(ModelErrorKind::Auth), primary_calls.clone()),
                ("secondary", None, secondary_calls.clone()),
            ],
        );
        let error = router
            .stream(request(None))
            .await
            .err()
            .expect("认证错误应直接失败");
        assert_eq!(error.kind, ModelErrorKind::Auth);
        assert_eq!(primary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(secondary_calls.load(Ordering::SeqCst), 0);
    }
}
