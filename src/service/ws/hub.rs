//! 进程内连接注册表：支撑单用户并发上限与后续消息中心推送。
//!
//! 多实例部署时由消息总线（`Bus`）承担跨节点分发，本模块只管理本进程连接。

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use tokio::sync::mpsc;

use super::protocol::Envelope;
use super::session::Outbound;

/// 按用户维护连接；锁只保护极短的临界区，发送使用非阻塞 `try_send`。
pub struct Hub {
    connections: Mutex<HashMap<i64, HashMap<String, mpsc::Sender<Outbound>>>>,
    max_per_user: usize,
}

impl Hub {
    /// 创建注册表，单用户并发上限至少为 1。
    pub fn new(max_per_user: usize) -> Self {
        Self {
            connections: Mutex::new(HashMap::new()),
            max_per_user: max_per_user.max(1),
        }
    }

    /// 当前用户在线连接数。
    pub fn connection_count(&self, user_id: i64) -> usize {
        self.connections()
            .get(&user_id)
            .map(HashMap::len)
            .unwrap_or(0)
    }

    /// 注册连接；超过单用户上限返回 `false`，由调用方负责告知并关闭。
    pub fn register(
        &self,
        user_id: i64,
        connection_id: &str,
        sender: mpsc::Sender<Outbound>,
    ) -> bool {
        let mut guard = self.connections();
        let connections = guard.entry(user_id).or_default();
        if connections.len() >= self.max_per_user {
            return false;
        }
        connections.insert(connection_id.to_string(), sender);
        true
    }

    /// 移除指定连接；用户无剩余连接时清理该用户条目。
    pub fn unregister(&self, user_id: i64, connection_id: &str) {
        let mut guard = self.connections();
        let Some(connections) = guard.get_mut(&user_id) else {
            return;
        };
        connections.remove(connection_id);
        if connections.is_empty() {
            guard.remove(&user_id);
        }
    }

    /// 向指定用户的全部连接推送；供消息中心与手动推送模块使用。
    ///
    /// 慢消费者缓冲写满时丢弃该条消息，不阻塞其它连接；已关闭的连接顺手清理。
    pub fn deliver_to_user(&self, user_id: i64, envelope: Envelope) -> usize {
        let mut guard = self.connections();
        let Some(connections) = guard.get_mut(&user_id) else {
            return 0;
        };
        let delivered = deliver(connections, &envelope);
        prune(connections);
        if connections.is_empty() {
            guard.remove(&user_id);
        }
        delivered
    }

    /// 向所有在线连接广播；供系统公告 / 运维通知 / 手动推送使用。
    pub fn broadcast(&self, envelope: Envelope) -> usize {
        let mut guard = self.connections();
        let mut delivered = 0;
        let mut empty_users = Vec::new();
        for (user_id, connections) in guard.iter_mut() {
            delivered += deliver(connections, &envelope);
            prune(connections);
            if connections.is_empty() {
                empty_users.push(*user_id);
            }
        }
        for user_id in empty_users {
            guard.remove(&user_id);
        }
        delivered
    }

    /// 在线用户数。
    pub fn online_user_count(&self) -> usize {
        self.connections().len()
    }

    /// 全部在线连接数。
    pub fn connection_count_total(&self) -> usize {
        self.connections().values().map(HashMap::len).sum()
    }

    fn connections(&self) -> MutexGuard<'_, HashMap<i64, HashMap<String, mpsc::Sender<Outbound>>>> {
        // 锁中毒说明上次持锁线程 panic；实时通道继续可用的收益高于传播 panic
        self.connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn deliver(connections: &HashMap<String, mpsc::Sender<Outbound>>, envelope: &Envelope) -> usize {
    let mut delivered = 0;
    for (connection_id, sender) in connections {
        match sender.try_send(Outbound::Envelope(envelope.clone())) {
            Ok(()) => delivered += 1,
            Err(mpsc::error::TrySendError::Full(_)) => {
                tracing::warn!(connection_id, "WebSocket 出站缓冲已满，丢弃一条下行消息");
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                tracing::debug!(connection_id, "WebSocket 连接已关闭，等待清理");
            }
        }
    }
    delivered
}

fn prune(connections: &mut HashMap<String, mpsc::Sender<Outbound>>) {
    connections.retain(|_, sender| !sender.is_closed());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::ws::protocol::{Envelope, system};
    use serde_json::json;

    fn notice() -> Envelope {
        Envelope::system(system::NOTICE, json!({ "title": "hi" }))
    }

    #[tokio::test]
    async fn rejects_connections_beyond_user_limit() {
        let hub = Hub::new(1);
        let (tx1, _rx1) = mpsc::channel(4);
        let (tx2, _rx2) = mpsc::channel(4);
        assert!(hub.register(1, "a", tx1));
        assert!(!hub.register(1, "b", tx2));
        assert_eq!(hub.connection_count(1), 1);
        assert_eq!(hub.connection_count(2), 0);
    }

    #[tokio::test]
    async fn unregister_clears_empty_users() {
        let hub = Hub::new(2);
        let (tx, _rx) = mpsc::channel(4);
        assert!(hub.register(7, "a", tx));
        hub.unregister(7, "a");
        assert_eq!(hub.connection_count(7), 0);
        assert!(hub.connections().is_empty());
    }

    #[tokio::test]
    async fn delivers_to_all_user_connections_and_drops_slow_consumer() {
        let hub = Hub::new(2);
        let (tx1, mut rx1) = mpsc::channel(1);
        let (tx2, mut rx2) = mpsc::channel(1);
        assert!(hub.register(1, "a", tx1));
        assert!(hub.register(1, "b", tx2));

        assert_eq!(hub.deliver_to_user(1, notice()), 2);
        // 两个连接缓冲都已写满，后续消息丢弃但不影响调用方
        assert_eq!(hub.deliver_to_user(1, notice()), 0);

        assert!(matches!(rx1.try_recv(), Ok(Outbound::Envelope(_))));
        assert!(matches!(rx2.try_recv(), Ok(Outbound::Envelope(_))));
    }

    #[tokio::test]
    async fn closed_connections_are_pruned() {
        let hub = Hub::new(2);
        let (tx, rx) = mpsc::channel(4);
        assert!(hub.register(3, "a", tx));
        drop(rx);
        assert_eq!(hub.broadcast(notice()), 0);
        assert_eq!(hub.connection_count(3), 0);
    }
}
