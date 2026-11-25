use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// 雪花 ID 布局：41 位毫秒时间戳 + 5 位数据中心 + 5 位工作节点 + 12 位序列。
/// 起始纪元固定为 2024-01-01T00:00:00Z，可用约 69 年。
pub const EPOCH_MS: i64 = 1_704_067_200_000;

const SEQUENCE_BITS: u64 = 12;
const WORKER_BITS: u64 = 5;
const DATACENTER_BITS: u64 = 5;
const SEQUENCE_MASK: u64 = (1 << SEQUENCE_BITS) - 1;
const MAX_WORKER_ID: u64 = (1 << WORKER_BITS) - 1;
const MAX_DATACENTER_ID: u64 = (1 << DATACENTER_BITS) - 1;
const WORKER_SHIFT: u64 = SEQUENCE_BITS;
const DATACENTER_SHIFT: u64 = SEQUENCE_BITS + WORKER_BITS;
const TIMESTAMP_SHIFT: u64 = SEQUENCE_BITS + WORKER_BITS + DATACENTER_BITS;
const MAX_ELAPSED: i64 = 1 << 41;

/// 统一雪花 ID 生成器：进程内单例，线程安全。
pub struct Snowflake {
    worker_id: u64,
    datacenter_id: u64,
    state: Mutex<State>,
}

struct State {
    last_ms: i64,
    sequence: u64,
}

impl Snowflake {
    /// 构造生成器；节点 id 与数据中心 id 须在 0-31 之间。
    pub fn new(worker_id: u8, datacenter_id: u8) -> anyhow::Result<Self> {
        if u64::from(worker_id) > MAX_WORKER_ID {
            anyhow::bail!("雪花工作节点 id 超出范围：{worker_id}，允许 0-{MAX_WORKER_ID}");
        }
        if u64::from(datacenter_id) > MAX_DATACENTER_ID {
            anyhow::bail!("雪花数据中心 id 超出范围：{datacenter_id}，允许 0-{MAX_DATACENTER_ID}");
        }
        Ok(Self {
            worker_id: u64::from(worker_id),
            datacenter_id: u64::from(datacenter_id),
            state: Mutex::new(State {
                last_ms: 0,
                sequence: 0,
            }),
        })
    }

    /// 生成下一个 ID。时钟回拨时沿用上次时间戳继续递增，保证单调且不重复。
    pub fn next_id(&self) -> anyhow::Result<i64> {
        self.next_id_at(now_ms()?)
    }

    fn next_id_at(&self, now_ms: i64) -> anyhow::Result<i64> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("雪花 id 生成器锁中毒"))?;

        let mut timestamp = now_ms.max(state.last_ms);
        if timestamp == state.last_ms {
            state.sequence = (state.sequence + 1) & SEQUENCE_MASK;
            if state.sequence == 0 {
                // 当前毫秒序列耗尽，推进到下一毫秒，避免阻塞调用方
                timestamp = state.last_ms + 1;
            }
        } else {
            state.sequence = 0;
        }
        state.last_ms = timestamp;

        let elapsed = timestamp - EPOCH_MS;
        if !(0..MAX_ELAPSED).contains(&elapsed) {
            anyhow::bail!("雪花 id 时间戳超出可用范围");
        }

        let id = ((elapsed as u64) << TIMESTAMP_SHIFT)
            | (self.datacenter_id << DATACENTER_SHIFT)
            | (self.worker_id << WORKER_SHIFT)
            | state.sequence;
        Ok(id as i64)
    }
}

fn now_ms() -> anyhow::Result<i64> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| anyhow::anyhow!("系统时间早于 Unix 纪元: {e}"))?;
    Ok(duration.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_out_of_range_worker_and_datacenter() {
        assert!(Snowflake::new(32, 0).is_err());
        assert!(Snowflake::new(0, 32).is_err());
        assert!(Snowflake::new(31, 31).is_ok());
    }

    #[test]
    fn ids_are_unique_and_monotonic() {
        let generator = Snowflake::new(1, 1).unwrap();
        let mut previous = 0;
        for offset in 0..10_000 {
            let id = generator.next_id_at(EPOCH_MS + offset).unwrap();
            assert!(id > previous, "id 必须严格递增");
            previous = id;
        }
    }

    #[test]
    fn same_millisecond_sequence_rolls_over_into_next_ms() {
        let generator = Snowflake::new(2, 3).unwrap();
        let start = EPOCH_MS + 1_000;
        let ids: Vec<i64> = (0..4_097)
            .map(|_| generator.next_id_at(start).unwrap())
            .collect();

        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "序列回绕后不能产生重复 id");
        assert!(
            ids.windows(2).all(|pair| pair[1] > pair[0]),
            "id 必须严格递增"
        );
    }

    #[test]
    fn clock_rollback_keeps_ids_monotonic() {
        let generator = Snowflake::new(4, 5).unwrap();
        let first = generator.next_id_at(EPOCH_MS + 2_000).unwrap();
        let second = generator.next_id_at(EPOCH_MS + 1_000).unwrap();
        assert!(second > first, "时钟回拨时仍应保持递增");
    }
}
