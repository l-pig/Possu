use super::Suggestion;
use chrono::{Datelike, Local, Months, NaiveDate, TimeDelta};
use regex::Regex;
use std::sync::LazyLock;

fn date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    match s {
        "今天" | "今日" | "today" => Some(today),
        "明天" => today.succ_opt(),
        "昨天" => today.pred_opt(),
        _ => NaiveDate::parse_from_str(&s.replace('/', "-"), "%F").ok(),
    }
}
pub(super) fn arithmetic(text: &str, today: NaiveDate) -> Option<Suggestion> {
    static EXPR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^([0-9]{4}[-/][0-9]{1,2}[-/][0-9]{1,2}|今天|今日|明天|昨天|today)\s*([+\-]|到|至)\s*(.+)$"
    ).unwrap()
    });
    static SPAN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,6})\s*(天|日|周|星期|月|个月|年|d|w|mo|y)?$").unwrap()
    });
    let caps = EXPR.captures(text)?;
    let start = date(&caps[1], today)?;
    let op = &caps[2];
    if let Some(end) = date(&caps[3], today) {
        let days = match op {
            "-" => start - end,
            "到" | "至" => end - start,
            _ => return None,
        }
        .num_days();
        return Suggestion::choices(
            "date",
            "日期差",
            "切换格式",
            vec![
                (format!("{days} 天"), format!("{start} {op} {end}")),
                (
                    format!("{} 小时", days * 24),
                    "每自然日按 24 小时计算".into(),
                ),
            ],
        );
    }
    let sign = match op {
        "+" => 1,
        "-" => -1,
        _ => return None,
    };
    let span = SPAN.captures(&caps[3])?;
    let n = span[1].parse::<u32>().ok()?;
    let end = match span.get(2).map_or("天", |v| v.as_str()) {
        "天" | "日" | "d" => start.checked_add_signed(TimeDelta::days(i64::from(n) * sign)),
        "周" | "星期" | "w" => start.checked_add_signed(TimeDelta::weeks(i64::from(n) * sign)),
        unit => {
            let months = Months::new(if matches!(unit, "年" | "y") {
                12 * n
            } else {
                n
            });
            if sign == 1 {
                start.checked_add_months(months)
            } else {
                start.checked_sub_months(months)
            }
        }
    }?;
    if !(1..=9999).contains(&end.year()) {
        return None;
    }
    let day =
        ["一", "二", "三", "四", "五", "六", "日"][end.weekday().num_days_from_monday() as usize];
    Suggestion::choices(
        "date",
        "日期计算",
        "切换格式",
        vec![
            (end.to_string(), format!("{text} · 星期{day}")),
            (
                format!("{}年{}月{}日 星期{day}", end.year(), end.month(), end.day()),
                format!("{text} · 自然日"),
            ),
        ],
    )
}

pub(super) fn cron(input: &str, now: chrono::DateTime<Local>) -> Option<Suggestion> {
    let text = input.strip_prefix("cron:").unwrap_or(input).trim();
    if text.len() > 120 || !text.is_ascii() {
        return None;
    }
    let parts: Vec<_> = text.split_whitespace().collect();
    if !matches!(parts.len(), 5 | 6) || parts.iter().any(|v| v.len() > 36) {
        return None;
    }
    let schedule = text.parse::<croner::Cron>().ok()?;
    let times: Vec<_> = schedule
        .iter_after(now)
        .take(3)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .collect();
    let description = match parts.as_slice() {
        [m, h, "*", "*", week @ ("1-5" | "*" | "MON-FRI")]
            if h.parse::<u8>().is_ok() && m.parse::<u8>().is_ok() =>
        {
            format!(
                "{} {h:0>2}:{m:0>2}",
                if *week == "*" {
                    "每天"
                } else {
                    "周一至周五"
                }
            )
        }
        [m, "*", "*", "*", "*"] if m.starts_with("*/") => format!("每 {} 分钟", &m[2..]),
        ["*", "*", "*", "*", "*"] => "每分钟".to_owned(),
        _ => text.to_owned(),
    };
    Suggestion::choices(
        "cron",
        "Cron",
        "下次触发",
        times
            .into_iter()
            .enumerate()
            .map(|(i, t)| (t, format!("{description} · 本地时间 · 未来第 {} 次", i + 1)))
            .collect(),
    )
}
