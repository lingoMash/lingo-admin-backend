use tokio::sync::mpsc;

use super::{BusResult, Subscription};

/// 空实现：消息总线未启用或连接降级时使用，调用方无需分支处理。
/// 发布为无操作，订阅立即结束（降级语义由装配根决定）。
#[derive(Clone)]
pub struct NoopBus;

impl NoopBus {
    /// 发布为空操作，永远成功。
    pub async fn publish(&self, _subject: &str, _payload: Vec<u8>) -> BusResult<()> {
        Ok(())
    }

    /// 返回立即结束的订阅。
    pub async fn subscribe(&self, _subject: &str) -> BusResult<Subscription> {
        // 发送端随函数返回被丢弃，接收端立即结束
        let (_tx, rx) = mpsc::channel(1);
        Ok(Subscription::new(rx))
    }

    /// 始终为未连接。
    pub fn is_connected(&self) -> bool {
        false
    }
}
