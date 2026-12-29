use chrono::{DateTime, Local, NaiveDateTime, Utc};

pub fn clock() -> String {
    Local::now().format("%m-%d %H:%M").to_string()
}

// NTFS and WinRT use 100 ns intervals since 1601-01-01 UTC.
fn file_time(ticks: u64) -> Option<DateTime<Utc>> {
    if ticks > i64::MAX as u64 {
        return None;
    }
    DateTime::from_timestamp(
        (ticks / 10_000_000) as i64 - 11_644_473_600,
        (ticks % 10_000_000) as u32 * 100,
    )
}
/// Whole seconds since a Windows file timestamp. Clamp backwards clock adjustments to zero.
pub fn elapsed(start: u64) -> u64 {
    file_time(start).map_or(0, |t| (Utc::now() - t).num_seconds().max(0) as u64)
}
fn display(time: NaiveDateTime, now: NaiveDateTime) -> String {
    time.format(if time.date() == now.date() {
        "今天 %H:%M"
    } else {
        "%m月%d日 %H:%M"
    })
    .to_string()
}
pub fn stamp(ticks: u64) -> String {
    let Some(utc) = file_time(ticks) else {
        return String::new();
    };
    let now = Local::now();
    // FileTimeToLocalFileTime uses the current offset, even for old records.
    display(
        utc.with_timezone(now.offset()).naive_local(),
        now.naive_local(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_time_boundaries() {
        assert_eq!(file_time(0).unwrap().to_string(), "1601-01-01 00:00:00 UTC");
        assert_eq!(
            file_time(116_444_736_000_000_000),
            Some(DateTime::UNIX_EPOCH)
        );
        assert!(file_time(u64::MAX).is_none());
    }
    #[test]
    fn local_day_boundary() {
        let now = DateTime::UNIX_EPOCH.naive_utc();
        assert_eq!(display(now, now), "今天 00:00");
        assert_eq!(
            display(now - chrono::Duration::minutes(1), now),
            "12月31日 23:59"
        );
    }
}
