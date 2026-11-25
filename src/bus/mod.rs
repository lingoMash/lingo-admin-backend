// 消息总线本期只提供连接与发布订阅骨架，业务模块接入前部分接口暂无调用方。
#![allow(dead_code)]

#[cfg(feature = "nats-bus")]
mod nats;
mod noop;

use std::fmt;

use tokio::sync::mpsc;

#[cfg(feature = "nats-bus")]
pub use nats::{NatsBus, NatsOptions};
pub use noop::NoopBus;

/// 订阅端收到的一条消息：主题 + 原始字节载荷，业务模块自行反序列化。
#[derive(Debug, Clone)]
pub struct BusMessage {
    /// 消息主题
    pub subject: String,
    /// 原始字节载荷
    pub payload: Vec<u8>,
}

/// 订阅句柄：具体实现把 broker 消息转发进通道，业务模块不感知客户端类型。
pub struct Subscription {
    rx: mpsc::Receiver<BusMessage>,
}

impl Subscription {
    fn new(rx: mpsc::Receiver<BusMessage>) -> Self {
        Self { rx }
    }

    /// 取下一条消息；订阅结束或后端降级关闭时返回 None。
    pub async fn next(&mut self) -> Option<BusMessage> {
        self.rx.recv().await
    }
}

/// 消息总线统一入口：业务模块只依赖本类型与 `BusError`，不感知具体实现。
/// 形态差异只出现在本枚举与装配根（规范 04）；nats 实现随 `nats-bus` feature 可整体剥离。
/// 总线只承载通知，不承担事务与一致性（规范 11）。
#[derive(Clone)]
pub enum Bus {
    /// 未启用或连接降级：发布为空操作，订阅立即结束
    Disabled(NoopBus),
    /// NATS 实现
    #[cfg(feature = "nats-bus")]
    Nats(NatsBus),
}

impl Bus {
    /// 发布一条消息（核心 NATS 语义 at-most-once，允许消息丢失）。
    pub async fn publish(&self, subject: &str, payload: Vec<u8>) -> BusResult<()> {
        match self {
            Bus::Disabled(bus) => bus.publish(subject, payload).await,
            #[cfg(feature = "nats-bus")]
            Bus::Nats(bus) => bus.publish(subject, payload).await,
        }
    }

    /// 订阅主题：消息经内部任务转发到通道，调用方在独立任务中消费。
    pub async fn subscribe(&self, subject: &str) -> BusResult<Subscription> {
        match self {
            Bus::Disabled(bus) => bus.subscribe(subject).await,
            #[cfg(feature = "nats-bus")]
            Bus::Nats(bus) => bus.subscribe(subject).await,
        }
    }

    /// 后端标识：none | nats
    pub fn backend(&self) -> &'static str {
        match self {
            Bus::Disabled(_) => "none",
            #[cfg(feature = "nats-bus")]
            Bus::Nats(_) => "nats",
        }
    }

    /// 与 broker 的连通状态；未启用或已断开时为 false。
    pub fn is_connected(&self) -> bool {
        match self {
            Bus::Disabled(bus) => bus.is_connected(),
            #[cfg(feature = "nats-bus")]
            Bus::Nats(bus) => bus.is_connected(),
        }
    }
}

/// 消息总线错误：只描述后端操作失败，不含业务语义。
#[derive(Debug)]
pub enum BusError {
    /// 总线后端操作失败
    Backend(String),
}

impl fmt::Display for BusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BusError::Backend(e) => write!(f, "消息总线后端错误: {e}"),
        }
    }
}

impl std::error::Error for BusError {}

/// 消息总线操作结果类型。
pub type BusResult<T> = Result<T, BusError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disabled_bus_publish_is_noop() {
        let bus = Bus::Disabled(NoopBus);
        bus.publish("subject", b"payload".to_vec()).await.unwrap();
        assert_eq!(bus.backend(), "none");
        assert!(!bus.is_connected());
    }

    #[tokio::test]
    async fn disabled_bus_subscription_ends_immediately() {
        let bus = Bus::Disabled(NoopBus);
        let mut subscription = bus.subscribe("subject").await.unwrap();
        assert!(subscription.next().await.is_none());
    }
}
