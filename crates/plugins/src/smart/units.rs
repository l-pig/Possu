use super::Suggestion;
use regex::Regex;
use std::sync::LazyLock;

// Parse the entire query so a filename or a search qualifier never becomes a quantity.
pub(super) fn quantity(text: &str) -> Option<(f64, String, Option<String>)> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^([+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+))\s*([a-z°℃℉]+|[\p{Han}]+?)(?:\s*(?:to|到|转|->|=)\s*([a-z°℃℉]+|[\p{Han}]+))?$"
    ).unwrap()
    });
    let c = NUMBER.captures(text)?;
    let value = c[1].parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some((
        value,
        c[2].to_ascii_lowercase(),
        c.get(3).map(|v| v.as_str().to_ascii_lowercase()),
    ))
}

fn display(value: f64) -> String {
    if value == 0. {
        return "0".into();
    }
    if value.abs() < 1e-9 || value.abs() >= 1e14 {
        return format!("{value:.8e}");
    }
    format!("{value:.10}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
const DATA: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
const IEC: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
fn storage(unit: &str) -> Option<usize> {
    DATA.iter()
        .zip(IEC)
        .position(|(a, b)| a.eq_ignore_ascii_case(unit) || b.eq_ignore_ascii_case(unit))
}
fn data(value: f64, src: &str, dst: Option<&str>) -> Option<Suggestion> {
    let a = storage(src)?;
    let b = match dst {
        Some(name) => storage(name)?,
        None if (value.abs() >= 1024. || a == 0) && a + 1 < DATA.len() => a + 1,
        None => a - 1,
    };
    let explicit = src.contains('i') || dst.is_some_and(|v| v.contains('i'));
    let mut rows = vec![];
    for base in [1024_f64, 1000.] {
        if explicit && base == 1000. {
            continue;
        }
        let u = if explicit { IEC } else { DATA };
        let n = value * base.powi(a as i32 - b as i32);
        if !n.is_finite() {
            return None;
        }
        rows.push((
            format!("{} {}", display(n), u[b]),
            format!("{} {} · {base} 进制", display(value), u[a]),
        ));
    }
    if explicit {
        rows.push((
            format!("{} B", display(value * 1024_f64.powi(a as i32))),
            "字节数".into(),
        ));
    }
    Suggestion::choices("unit", "单位换算", "切换进制/单位", rows)
}
type Unit = (&'static str, &'static str, f64);
const GROUPS: &[&[Unit]] = &[
    &[
        ("km", "千米|公里", 1000.),
        ("m", "米", 1.),
        ("cm", "厘米", 0.01),
        ("mm", "毫米", 0.001),
        ("in", "英寸", 0.0254),
        ("ft", "英尺", 0.3048),
        ("mi", "英里", 1609.344),
    ],
    &[
        ("kg", "千克|公斤", 1000.),
        ("g", "克", 1.),
        ("mg", "毫克", 0.001),
        ("lb", "磅", 453.59237),
        ("斤", "市斤", 500.),
    ],
    &[
        ("h", "小时", 3600.),
        ("min", "分钟", 60.),
        ("s", "秒", 1.),
        ("ms", "毫秒", 0.001),
        ("d", "天", 86400.),
    ],
    &[("L", "升", 1.), ("mL", "毫升", 0.001)],
];
fn matches(unit: &Unit, key: &str) -> bool {
    unit.0.eq_ignore_ascii_case(key) || unit.1.split('|').any(|s| s == key)
}
fn temp(key: &str) -> Option<usize> {
    match key {
        "c" | "℃" | "°c" | "摄氏度" => Some(0),
        "f" | "℉" | "°f" | "华氏度" => Some(1),
        "k" | "开尔文" => Some(2),
        _ => None,
    }
}
pub(super) fn convert(value: f64, src: &str, dst: Option<&str>) -> Option<Suggestion> {
    if storage(src).is_some() {
        return data(value, src, dst);
    }
    let mut rows = Vec::new();
    if let Some(a) = temp(src) {
        let c = match a {
            0 => value,
            1 => (value - 32.) / 1.8,
            _ => value - 273.15,
        };
        if c < -273.15 {
            return None;
        }
        let names = ["°C", "°F", "K"];
        for (i, n) in [c, c * 1.8 + 32., c + 273.15].into_iter().enumerate() {
            if i != a && n.is_finite() && dst.is_none_or(|key| temp(key) == Some(i)) {
                rows.push((
                    format!("{} {}", display(n), names[i]),
                    format!("{} {} · 温度", display(value), names[a]),
                ));
            }
        }
    } else {
        let group = GROUPS.iter().find(|g| g.iter().any(|u| matches(u, src)))?;
        let from = group.iter().find(|u| matches(u, src))?;
        for to in *group {
            if from.0 == to.0 || dst.is_some_and(|key| !matches(to, key)) {
                continue;
            }
            let n = value * from.2 / to.2;
            if n.is_finite() {
                rows.push((
                    format!("{} {}", display(n), to.0),
                    format!("{} {} → {}", display(value), from.0, to.0),
                ));
            }
        }
    }
    Suggestion::choices("unit", "单位换算", "切换单位", rows)
}
