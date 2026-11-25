use chrono::{DateTime, Utc};

/// 将 UTC 时间转换为 13 位毫秒 Unix 时间戳。
///
/// 规范 10 §3：API 时间字段统一使用毫秒时间戳，转换集中在此处，业务模块不得自行调用转换方法。
pub fn unix_millis(at: DateTime<Utc>) -> i64 {
    at.timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn converts_epoch_to_millis() {
        let at = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(unix_millis(at), 1_704_067_200_000);
    }

    #[test]
    fn keeps_subsecond_precision() {
        let at = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 1).unwrap() + Duration::milliseconds(234);
        assert_eq!(unix_millis(at), 1_704_067_201_234);
    }
}
