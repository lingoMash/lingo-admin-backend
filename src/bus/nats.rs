use std::time::Duration;

use async_nats::connection::State;
use async_nats::{Client, ConnectOptions, Event, ServerAddr};
use futures_util::StreamExt;
use tokio::sync::mpsc;

use super::{BusError, BusMessage, BusResult, Subscription};

/// 订阅转发通道容量：消费端处理慢时暂存上限，超过后转发任务等待（背压）。
const SUBSCRIBER_BUFFER: usize = 64;
/// 重连 / 发布重试的单次退避上限。
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// NATS 连接与发布重试参数：由装配根从配置映射，实现本身不依赖应用配置结构。
#[derive(Debug, Clone, Copy)]
pub struct NatsOptions {
    /// 建连超时
    pub connect_timeout: Duration,
    /// 连续重连失败多少次后放弃；0 表示不限
    pub max_reconnects: usize,
    /// 重连间隔基数：按失败次数指数退避
    pub reconnect_delay: Duration,
    /// 发布失败后的重试次数；0 表示不重试
    pub publish_retry_attempts: u32,
    /// 发布重试的退避基数：按重试次数指数递增
    pub publish_retry_backoff: Duration,
}

impl Default for NatsOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            max_reconnects: 60,
            reconnect_delay: Duration::from_millis(500),
            publish_retry_attempts: 3,
            publish_retry_backoff: Duration::from_millis(200),
        }
    }
}

/// NATS 消息总线：核心 NATS（at-most-once），不承担消息持久化与重投。
/// 客户端单连接多路复用，断线由 async-nats 自动重连并恢复订阅；
/// 发布失败按配置做有界重试与指数退避（at-most-once 语义下可能重复投递）。
/// 仅在编译启用 `nats-bus` feature 时可用；连接与协议细节全部收敛在本实现内。
#[derive(Clone)]
pub struct NatsBus {
    client: Client,
    publish_retry_attempts: u32,
    publish_retry_backoff: Duration,
}

impl NatsBus {
    /// 建立连接：地址不可达或认证失败时返回错误，由装配根决定降级策略。
    pub async fn connect(url: &str, options: &NatsOptions) -> anyhow::Result<Self> {
        let addr: ServerAddr = url
            .parse()
            .map_err(|e| anyhow::anyhow!("解析 NATS 连接串失败: {e}"))?;
        let reconnect_base = options.reconnect_delay;
        let mut connect_options = ConnectOptions::new()
            .connection_timeout(options.connect_timeout)
            .max_reconnects(options.max_reconnects)
            .reconnect_delay_callback(move |attempts| backoff(reconnect_base, attempts))
            .event_callback(|event| async move { log_event(event) });
        // async-nats 不读取连接串里的 userinfo，认证信息需显式交给客户端：
        // user:pass@ 为用户名密码，单个 token@ 为令牌
        match (addr.username(), addr.password()) {
            (Some(user), Some(password)) => {
                connect_options =
                    connect_options.user_and_password(user.to_string(), password.to_string());
            }
            (Some(token), None) => {
                connect_options = connect_options.token(token.to_string());
            }
            (None, _) => {}
        }
        let client = connect_options
            .connect(addr)
            .await
            .map_err(|e| anyhow::anyhow!("连接 NATS 失败: {e}"))?;
        Ok(Self {
            client,
            publish_retry_attempts: options.publish_retry_attempts,
            publish_retry_backoff: options.publish_retry_backoff,
        })
    }

    /// 发布消息：失败按配置退避重试；重试次数用尽后返回最后一次错误。
    pub async fn publish(&self, subject: &str, payload: Vec<u8>) -> BusResult<()> {
        let attempts = self.publish_retry_attempts.max(1);
        let mut attempt: u32 = 1;
        loop {
            match self
                .client
                .publish(subject.to_string(), payload.clone().into())
                .await
            {
                Ok(()) => return Ok(()),
                Err(error) if attempt >= attempts => {
                    return Err(BusError::Backend(error.to_string()));
                }
                Err(error) => {
                    let delay = backoff(self.publish_retry_backoff, attempt as usize);
                    tracing::warn!(
                        %error,
                        subject,
                        attempt,
                        backoff_ms = delay.as_millis() as u64,
                        "NATS 发布失败，退避后重试"
                    );
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                }
            }
        }
    }

    /// 订阅主题：后台任务把消息转发到通道，消费端丢弃后转发终止。
    pub async fn subscribe(&self, subject: &str) -> BusResult<Subscription> {
        let mut subscriber = self
            .client
            .subscribe(subject.to_string())
            .await
            .map_err(|e| BusError::Backend(e.to_string()))?;
        let (tx, rx) = mpsc::channel(SUBSCRIBER_BUFFER);
        tokio::spawn(async move {
            while let Some(message) = subscriber.next().await {
                let message = BusMessage {
                    subject: message.subject.to_string(),
                    payload: message.payload.to_vec(),
                };
                // 接收端丢弃后结束转发，取消订阅随之生效
                if tx.send(message).await.is_err() {
                    break;
                }
            }
        });
        Ok(Subscription::new(rx))
    }

    /// 与 broker 的连通状态；已断开或重连中时为 false。
    pub fn is_connected(&self) -> bool {
        matches!(self.client.connection_state(), State::Connected)
    }
}

/// 退避时长：以基数为起点按次数翻倍，单次不超过 [`MAX_BACKOFF`]。
fn backoff(base: Duration, attempt: usize) -> Duration {
    let shift = attempt.saturating_sub(1).min(6) as u32;
    (base * (1u32 << shift)).min(MAX_BACKOFF)
}

/// 连接事件统一落日志，便于观察断连与自动重连。
fn log_event(event: Event) {
    match event {
        Event::Connected => tracing::info!("NATS 连接已建立"),
        Event::Disconnected => tracing::warn!("NATS 连接断开，客户端开始自动重连"),
        Event::Closed => tracing::warn!("NATS 连接已关闭，不再重连"),
        Event::SlowConsumer(subscription) => {
            tracing::warn!(subscription, "NATS 订阅消费过慢，消息可能被丢弃")
        }
        Event::ServerError(error) => tracing::error!(%error, "NATS 服务端错误"),
        Event::ClientError(error) => tracing::error!(%error, "NATS 客户端错误"),
        other => tracing::debug!(event = %other, "NATS 事件"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_exponentially_and_caps() {
        let base = Duration::from_millis(500);
        assert_eq!(backoff(base, 1), Duration::from_millis(500));
        assert_eq!(backoff(base, 2), Duration::from_millis(1000));
        assert_eq!(backoff(base, 3), Duration::from_millis(2000));
        assert_eq!(backoff(base, 7), MAX_BACKOFF);
        assert_eq!(backoff(base, 100), MAX_BACKOFF);
    }
}
