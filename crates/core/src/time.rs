use chrono::{DateTime, Datelike, Local, LocalResult, NaiveDate, NaiveDateTime, Utc};

pub fn recording_name(with_millis: bool) -> String {
    Local::now()
        .format(if with_millis {
            "Possu_Record_%Y%m%d_%H%M%S_%3f.mp4"
        } else {
            "Possu_Record_%Y%m%d_%H%M%S.mp4"
        })
        .to_string()
}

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
/// Absolute local modification time for the file picker columns.
pub fn file_date(ticks: u64) -> String {
    file_time(ticks)
        .map(|t| t.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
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

pub struct UnixTime {
    pub seconds: String,
    pub millis: String,
    pub offset: String,
    pub explicit_offset: bool,
}

/// Dates without an offset use the system time zone on the supplied date.
/// Never silently choose one of two instants during a daylight saving fold.
pub fn unix_time(input: &str) -> Result<UnixTime, &'static str> {
    let input = input.trim();
    let (time, explicit_offset) = if let Ok(time) = DateTime::parse_from_rfc3339(input) {
        (time, true)
    } else {
        let normalized = input.replace('/', "-").replace('T', " ");
        let date = NaiveDateTime::parse_from_str(&normalized, "%F %H:%M:%S%.f")
            .or_else(|_| NaiveDateTime::parse_from_str(&normalized, "%F %H:%M"))
            .or_else(|_| NaiveDate::parse_from_str(&normalized, "%F").map(|day| day.into()))
            .map_err(|_| "日期时间无效，请按 2023-11-15 06:13:20.123 的格式输入")?;
        if !(1..=9999).contains(&date.year()) {
            return Err("日期超出范围");
        }
        let local = match date.and_local_timezone(Local) {
            LocalResult::Single(time) => time,
            LocalResult::Ambiguous(..) => {
                return Err("该本地时间对应两个时刻，请指定时区偏移，例如 -04:00");
            }
            LocalResult::None => return Err("该时间在本地时区不存在，请检查日期和时区"),
        };
        (local.fixed_offset(), false)
    };
    if !(1..=9999).contains(&time.year()) || time.timestamp_subsec_nanos() >= 1_000_000_000 {
        return Err("日期时间超出范围");
    }
    Ok(UnixTime {
        seconds: time.timestamp().to_string(),
        millis: time.timestamp_millis().to_string(),
        offset: time.format("%:z").to_string(),
        explicit_offset,
    })
}

pub struct Timestamp {
    pub local: String,
    pub offset: String,
    pub milliseconds: bool,
    pub digits: usize,
}

/// Integer Unix timestamps overlap near the epoch. An explicit suffix overrides
/// the magnitude heuristic for early milliseconds and distant dates in seconds.
pub fn timestamp(input: &str) -> Result<Timestamp, &'static str> {
    let input = input.trim();
    let (digits, unit) = if let Some(ms) = input.strip_suffix("ms") {
        (ms.trim_end(), Some(true))
    } else if let Some(s) = input.strip_suffix('s') {
        (s.trim_end(), Some(false))
    } else {
        (input, None)
    };
    let value = digits
        .parse::<i64>()
        .map_err(|_| "请输入 Unix 秒、毫秒或日期时间，例如 2023-11-15 06:13:20")?;
    let milliseconds = unit.unwrap_or(value.unsigned_abs() >= 100_000_000_000);
    let utc = if milliseconds {
        DateTime::from_timestamp_millis(value)
    } else {
        DateTime::from_timestamp(value, 0)
    }
    .filter(|date| (1..=9999).contains(&date.year()))
    .ok_or("时间戳超出范围")?;
    let local = utc.with_timezone(&Local);
    let format = if milliseconds {
        "%Y-%m-%d %H:%M:%S%.3f"
    } else {
        "%Y-%m-%d %H:%M:%S"
    };
    Ok(Timestamp {
        local: local.format(format).to_string(),
        offset: local.format("%:z").to_string(),
        milliseconds,
        digits: digits.trim_start_matches(['+', '-']).len(),
    })
}

#[cfg(test)]
mod timestamp_tests {
    use super::*;
    #[test]
    fn local_date_roundtrip() {
        let local = timestamp("1700000000123").unwrap();
        let unix = unix_time(&local.local).unwrap();
        assert_eq!(unix.seconds, "1700000000");
        assert_eq!(unix.millis, "1700000000123");
        assert_eq!(unix.offset, local.offset);
        assert!(!unix.explicit_offset);
        for date in [
            "2024/02/29 00:00",
            "2024-02-29T00:00:00",
            "2024-02-29 00:00:00.000",
        ] {
            assert_eq!(
                unix_time(date).unwrap().millis,
                unix_time("2024-02-29").unwrap().millis
            );
        }
    }
    #[test]
    fn explicit_offset_and_epoch() {
        for date in ["2023-11-15T06:13:20.123+08:00", "2023-11-14 22:13:20.123Z"] {
            let unix = unix_time(date).unwrap();
            assert!(unix.explicit_offset);
            assert_eq!(unix.millis, "1700000000123");
            assert_eq!(unix.seconds, "1700000000");
        }
        let before = unix_time("1969-12-31T23:59:59.999Z").unwrap();
        assert_eq!(before.millis, "-1");
        assert_eq!(before.seconds, "-1");
        for date in [
            "2023-02-29",
            "2023-13-01",
            "2024-01-01 24:01",
            "2024-01-01T23:59:60Z",
            "2024-01-01 12:00oops",
        ] {
            assert!(unix_time(date).is_err(), "{date}");
        }
    }
    #[test]
    fn automatic_units_and_precision() {
        for (seconds, millis) in [
            ("1700000000", "1700000000123"),
            ("-1700000000", "-1699999999877"),
            ("946684800", "946684800123"),
        ] {
            let second = timestamp(seconds).unwrap();
            let ms = timestamp(millis).unwrap();
            assert!(!second.milliseconds && ms.milliseconds);
            assert_eq!(format!("{}.123", second.local), ms.local);
            assert_eq!(second.offset, ms.offset);
        }
        assert!(timestamp("1700000000000").unwrap().local.ends_with(".000"));
        assert_eq!(
            timestamp(" 0 ").unwrap().local,
            DateTime::UNIX_EPOCH
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        );
    }
    #[test]
    fn ambiguous_and_invalid_inputs() {
        assert!(timestamp("-1 ms").unwrap().local.ends_with(".999"));
        assert!(!timestamp("100000000000s").unwrap().milliseconds);
        assert!(!timestamp("99999999999").unwrap().milliseconds);
        assert!(timestamp("100000000000").unwrap().milliseconds);
        for bad in [
            "",
            "1.2",
            "s",
            "12abc",
            "9223372036854775808",
            "-9223372036854775808",
            "1700000000000000",
        ] {
            assert!(timestamp(bad).is_err(), "{bad}");
        }
    }
}
