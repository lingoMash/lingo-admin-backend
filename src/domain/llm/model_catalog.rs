//! 模型清单：名称解析、启用状态与降级顺序的纯函数。
//!
//! 只描述元数据，不持有适配器；具体调用与降级由 `service/llm/router` 负责。
//! `provider` / `base_url` / `api_key_env` 留空表示沿用 `[llm]` 配置。

/// 单个模型的元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSpec {
    /// 模型名，作为路由键
    pub name: String,
    /// 提供方；空表示沿用 `[llm].provider`
    pub provider: String,
    /// 自定义端点；空表示沿用 `[llm].base_url`
    pub base_url: String,
    /// API Key 环境变量名；空表示沿用 `[llm].api_key_env`
    pub api_key_env: String,
    /// 输入单价：每百万 token 的微元数
    pub price_input_micros: i64,
    /// 输出单价：每百万 token 的微元数
    pub price_output_micros: i64,
    /// 降级顺序：数值小的优先，相同时按名称排序
    pub fallback_order: i32,
    /// 是否参与路由；停用模型不进入降级链
    pub enabled: bool,
}

impl ModelSpec {
    /// 提供方：留空时回退到默认提供方。
    pub fn provider_or<'a>(&'a self, default: &'a str) -> &'a str {
        if self.provider.trim().is_empty() {
            default
        } else {
            self.provider.as_str()
        }
    }
}

/// 模型清单：默认模型 + 按降级顺序排序的元数据。
#[derive(Debug, Clone)]
pub struct ModelCatalog {
    default: String,
    specs: Vec<ModelSpec>,
}

impl ModelCatalog {
    /// 构造清单；顺序按 `fallback_order`、名称稳定排序。
    pub fn new(default: impl Into<String>, mut specs: Vec<ModelSpec>) -> Self {
        specs.sort_by(|left, right| {
            left.fallback_order
                .cmp(&right.fallback_order)
                .then_with(|| left.name.cmp(&right.name))
        });
        Self {
            default: default.into(),
            specs,
        }
    }

    /// 默认模型名。
    pub fn default_model(&self) -> &str {
        &self.default
    }

    /// 按名称精确查找，包含停用模型。
    pub fn find(&self, name: &str) -> Option<&ModelSpec> {
        let name = name.trim();
        self.specs.iter().find(|spec| spec.name == name)
    }

    /// 解析请求模型：空值取默认模型；未注册或已停用返回说明。
    pub fn resolve(&self, requested: Option<&str>) -> Result<&ModelSpec, String> {
        let name = requested
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(self.default.as_str());
        match self.find(name) {
            Some(spec) if spec.enabled => Ok(spec),
            Some(_) => Err(format!("模型已停用：{name}")),
            None => Err(format!("模型未注册：{name}")),
        }
    }

    /// 降级链：主模型在前，其余启用模型按清单顺序。
    ///
    /// 调用方传入的模型应已通过 [`resolve`](Self::resolve) 校验。
    pub fn chain(&self, name: &str) -> Vec<&ModelSpec> {
        let name = name.trim();
        let mut chain = Vec::with_capacity(self.specs.len());
        if let Some(primary) = self.find(name) {
            chain.push(primary);
        }
        chain.extend(
            self.specs
                .iter()
                .filter(|spec| spec.enabled && spec.name != name),
        );
        chain
    }

    /// 全部模型（含停用），供状态接口展示。
    pub fn list(&self) -> &[ModelSpec] {
        &self.specs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, order: i32, enabled: bool) -> ModelSpec {
        ModelSpec {
            name: name.to_string(),
            provider: String::new(),
            base_url: String::new(),
            api_key_env: String::new(),
            price_input_micros: 1,
            price_output_micros: 2,
            fallback_order: order,
            enabled,
        }
    }

    #[test]
    fn resolve_uses_default_or_requested_name() {
        let catalog = ModelCatalog::new(
            "primary",
            vec![spec("primary", 0, true), spec("secondary", 1, true)],
        );
        assert_eq!(catalog.resolve(None).unwrap().name, "primary");
        assert_eq!(catalog.resolve(Some("  ")).unwrap().name, "primary");
        assert_eq!(
            catalog.resolve(Some("secondary")).unwrap().name,
            "secondary"
        );
    }

    #[test]
    fn resolve_rejects_unknown_and_disabled_models() {
        let catalog = ModelCatalog::new(
            "primary",
            vec![spec("primary", 0, true), spec("legacy", 1, false)],
        );
        assert!(
            catalog
                .resolve(Some("missing"))
                .unwrap_err()
                .contains("未注册")
        );
        assert!(
            catalog
                .resolve(Some("legacy"))
                .unwrap_err()
                .contains("已停用")
        );
    }

    #[test]
    fn chain_puts_primary_first_and_skips_disabled() {
        let catalog = ModelCatalog::new(
            "primary",
            vec![
                spec("third", 2, true),
                spec("primary", 0, true),
                spec("legacy", 1, false),
                spec("second", 1, true),
            ],
        );
        let names: Vec<&str> = catalog
            .chain("primary")
            .into_iter()
            .map(|spec| spec.name.as_str())
            .collect();
        assert_eq!(names, vec!["primary", "second", "third"]);
    }

    #[test]
    fn specs_are_sorted_by_fallback_order_then_name() {
        let catalog = ModelCatalog::new(
            "b",
            vec![spec("c", 2, true), spec("b", 0, true), spec("a", 0, true)],
        );
        let names: Vec<&str> = catalog
            .list()
            .iter()
            .map(|spec| spec.name.as_str())
            .collect();
        assert_eq!(names, vec!["a", "b", "c"]);
    }
}
