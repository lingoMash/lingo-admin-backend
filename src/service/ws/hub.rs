//! 进程内连接注册表：支撑单用户并发上限、在线视图与消息推送投递。
//!
//! 多实例部署时由消息总线（`Bus`）承担跨节点分发，本模块只管理本进程连接。

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use tokio::sync::mpsc;

use super::protocol::Envelope;
use super::session::Outbound;

/// 连接元数据：仅供在线列表展示，不包含任何令牌内容。
#[derive(Debug, Clone)]
pub struct ConnectionMeta {
    /// 连接所属用户 id
    pub user_id: i64,
    /// 本次连接的唯一标识
    pub connection_id: String,
    /// 连接建立时间（毫秒时间戳）
    pub connected_at: i64,
    /// 客户端 IP
    pub ip: Option<String>,
    /// 客户端 User-Agent
    pub user_agent: Option<String>,
}

/// 单条连接：出站通道 + 展示元数据。
struct Connection {
    sender: mpsc::Sender<Outbound>,
    meta: ConnectionMeta,
}

/// 按用户维护连接；锁只保护极短的临界区，发送使用非阻塞 `try_send`。
pub struct Hub {
    connections: Mutex<HashMap<i64, HashMap<String, Connection>>>,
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
    #[cfg(test)]
    pub fn connection_count(&self, user_id: i64) -> usize {
        self.connections()
            .get(&user_id)
            .map(HashMap::len)
            .unwrap_or(0)
    }

    /// 注册连接；超过单用户上限返回 `false`，由调用方负责告知并关闭。
    pub fn register(&self, meta: ConnectionMeta, sender: mpsc::Sender<Outbound>) -> bool {
        let mut guard = self.connections();
        let connections = guard.entry(meta.user_id).or_default();
        if connections.len() >= self.max_per_user {
            return false;
        }
        let connection_id = meta.connection_id.clone();
        connections.insert(connection_id, Connection { sender, meta });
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

    /// 向指定用户的全部连接推送；供消息推送模块使用。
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

    /// 向所有在线连接广播；供全部在线推送使用。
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

    /// 全部连接的元数据快照；读取时顺手清理已关闭的连接。
    pub fn snapshot(&self) -> Vec<ConnectionMeta> {
        let mut guard = self.connections();
        let mut metas = Vec::new();
        let mut empty_users = Vec::new();
        for (user_id, connections) in guard.iter_mut() {
            prune(connections);
            if connections.is_empty() {
                empty_users.push(*user_id);
                continue;
            }
            metas.extend(
                connections
                    .values()
                    .map(|connection| connection.meta.clone()),
            );
        }
        for user_id in empty_users {
            guard.remove(&user_id);
        }
        metas
    }

    /// 强制用户下线：向该用户全部连接先下发提示信封，再下发关闭指令并移除注册项。
    ///
    /// 返回受影响的连接数；`try_send` 失败（缓冲已满/已关闭）不影响移除，
    /// 正确下线仍由令牌版本复核兜底。
    pub fn kick_user(
        &self,
        user_id: i64,
        envelope: Envelope,
        code: u16,
        reason: &'static str,
    ) -> usize {
        let mut guard = self.connections();
        let Some(connections) = guard.remove(&user_id) else {
            return 0;
        };
        let affected = connections.len();
        for (connection_id, connection) in &connections {
            match connection
                .sender
                .try_send(Outbound::Envelope(envelope.clone()))
            {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    tracing::warn!(connection_id, "WebSocket 出站缓冲已满，跳过下线提示");
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {}
            }
            match connection.sender.try_send(Outbound::Close { code, reason }) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    tracing::warn!(connection_id, "WebSocket 出站缓冲已满，关闭指令未能入队");
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {}
            }
        }
        affected
    }

    /// 在线用户数。
    pub fn online_user_count(&self) -> usize {
        self.connections().len()
    }

    /// 全部在线连接数。
    pub fn connection_count_total(&self) -> usize {
        self.connections().values().map(HashMap::len).sum()
    }

    /// 在线用户 id 快照（去重）；供推送按接收人落库使用。
    pub fn online_user_ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self
            .snapshot()
            .into_iter()
            .map(|meta| meta.user_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn connections(&self) -> MutexGuard<'_, HashMap<i64, HashMap<String, Connection>>> {
        // 锁中毒说明上次持锁线程 panic；实时通道继续可用的收益高于传播 panic
        self.connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn deliver(connections: &HashMap<String, Connection>, envelope: &Envelope) -> usize {
    let mut delivered = 0;
    for (connection_id, connection) in connections {
        match connection
            .sender
            .try_send(Outbound::Envelope(envelope.clone()))
        {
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

fn prune(connections: &mut HashMap<String, Connection>) {
    connections.retain(|_, connection| !connection.sender.is_closed());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::ws::protocol::{Envelope, system};
    use serde_json::json;

    fn notice() -> Envelope {
        Envelope::system(system::NOTICE, json!({ "title": "hi" }))
    }

    fn meta(user_id: i64, connection_id: &str) -> ConnectionMeta {
        ConnectionMeta {
            user_id,
            connection_id: connection_id.to_string(),
            connected_at: 1_700_000_000_000,
            ip: Some("127.0.0.1".to_string()),
            user_agent: Some("test-agent".to_string()),
        }
    }

    #[tokio::test]
    async fn rejects_connections_beyond_user_limit() {
        let hub = Hub::new(1);
        let (tx1, _rx1) = mpsc::channel(4);
        let (tx2, _rx2) = mpsc::channel(4);
        assert!(hub.register(meta(1, "a"), tx1));
        assert!(!hub.register(meta(1, "b"), tx2));
        assert_eq!(hub.connection_count(1), 1);
        assert_eq!(hub.connection_count(2), 0);
    }

    #[tokio::test]
    async fn unregister_clears_empty_users() {
        let hub = Hub::new(2);
        let (tx, _rx) = mpsc::channel(4);
        assert!(hub.register(meta(7, "a"), tx));
        hub.unregister(7, "a");
        assert_eq!(hub.connection_count(7), 0);
        assert!(hub.connections().is_empty());
    }

    #[tokio::test]
    async fn delivers_to_all_user_connections_and_drops_slow_consumer() {
        let hub = Hub::new(2);
        let (tx1, mut rx1) = mpsc::channel(1);
        let (tx2, mut rx2) = mpsc::channel(1);
        assert!(hub.register(meta(1, "a"), tx1));
        assert!(hub.register(meta(1, "b"), tx2));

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
        assert!(hub.register(meta(3, "a"), tx));
        drop(rx);
        assert_eq!(hub.broadcast(notice()), 0);
        assert_eq!(hub.connection_count(3), 0);
    }

    #[tokio::test]
    async fn snapshot_exposes_connection_metadata() {
        let hub = Hub::new(2);
        let (tx, _rx) = mpsc::channel(4);
        assert!(hub.register(meta(7, "a"), tx));

        let snapshot = hub.snapshot();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].user_id, 7);
        assert_eq!(snapshot[0].connection_id, "a");
        assert_eq!(snapshot[0].connected_at, 1_700_000_000_000);
        assert_eq!(snapshot[0].ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(snapshot[0].user_agent.as_deref(), Some("test-agent"));
    }

    #[tokio::test]
    async fn snapshot_prunes_closed_connections() {
        let hub = Hub::new(2);
        let (tx, rx) = mpsc::channel(4);
        assert!(hub.register(meta(3, "a"), tx));
        drop(rx);

        assert!(hub.snapshot().is_empty());
        assert_eq!(hub.online_user_count(), 0);
    }

    #[tokio::test]
    async fn kick_user_sends_kick_then_close() {
        let hub = Hub::new(2);
        let (tx, mut rx) = mpsc::channel(4);
        assert!(hub.register(meta(5, "a"), tx));

        let kick = Envelope::system(system::KICK, json!({ "reason": "kicked" }));
        assert_eq!(hub.kick_user(5, kick, 4403, "kicked"), 1);

        assert!(matches!(
            rx.try_recv(),
            Ok(Outbound::Envelope(envelope)) if envelope.subtype == system::KICK
        ));
        assert!(matches!(
            rx.try_recv(),
            Ok(Outbound::Close {
                code: 4403,
                reason: "kicked"
            })
        ));
        assert_eq!(hub.connection_count(5), 0);
        assert_eq!(hub.online_user_count(), 0);
    }

    #[tokio::test]
    async fn kick_user_removes_connection_even_when_buffer_is_full() {
        let hub = Hub::new(2);
        let (tx, mut rx) = mpsc::channel(1);
        assert!(hub.register(meta(9, "a"), tx));
        // 先占满缓冲：下线提示与关闭帧都无法入队，但在线视图仍必须移除
        assert_eq!(hub.deliver_to_user(9, notice()), 1);

        assert_eq!(hub.kick_user(9, notice(), 4403, "kicked"), 1);
        assert_eq!(hub.connection_count(9), 0);
        assert!(matches!(rx.try_recv(), Ok(Outbound::Envelope(_))));
    }
}
