//! Pure, bounded recognition. No network, file I/O, or extension execution.
mod calendar;
pub mod fx;
mod radix;
mod text;
mod units;
use crate::calculator::calculate;
use possu_core::time::{timestamp, unix_time};

pub struct Suggestion {
    pub tool: &'static str,
    pub label: &'static str,
    pub value: String,
    pub swatch: Option<u32>,
    pub alternate: Option<String>,
    pub detail: String,
    pub tab: Option<&'static str>,
    pub expanded: bool,
    options: Vec<(String, String)>,
}
impl Suggestion {
    fn new(tool: &'static str, label: &'static str, value: String) -> Self {
        Self {
            tool,
            label,
            value,
            swatch: None,
            alternate: None,
            detail: String::new(),
            tab: None,
            expanded: false,
            options: vec![],
        }
    }
    fn choices(
        tool: &'static str,
        label: &'static str,
        tab: &'static str,
        mut options: Vec<(String, String)>,
    ) -> Option<Self> {
        if options.is_empty() {
            return None;
        }
        let (value, detail) = options.remove(0);
        let mut row = Self::new(tool, label, value);
        row.detail = detail;
        row.tab = Some(if options.is_empty() {
            "完整预览"
        } else {
            tab
        });
        row.options = options;
        Some(row)
    }
    pub fn qr(value: String) -> Self {
        Self::choices(
            "qr",
            "二维码",
            "完整预览",
            vec![(value, "本机识别 · 仅复制文本".into())],
        )
        .unwrap()
    }
    pub fn toggle(&mut self) {
        if self.tab.is_some() {
            if self.options.is_empty() {
                self.expanded = !self.expanded;
                return;
            }
            let (value, detail) = self.options.remove(0);
            self.options.push((
                std::mem::replace(&mut self.value, value),
                std::mem::replace(&mut self.detail, detail),
            ));
            return;
        }
        if let Some(other) = &mut self.alternate {
            std::mem::swap(&mut self.value, other);
            self.label = if self.label == "Unix 秒" {
                "Unix 毫秒"
            } else {
                "Unix 秒"
            };
        }
    }
}

// Validate first, then change whitespace only. Re-serializing a Value could
// reorder keys, discard duplicate keys or round numeric identifiers.
pub(crate) fn json(text: &str, pretty: bool) -> Result<String, &'static str> {
    serde_json::from_str::<serde_json::Value>(text).map_err(|_| "请输入有效的 JSON")?;
    let mut output = String::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut prev = ' ';
    let mut depth = 0usize;
    for c in text.chars() {
        if output.len() > possu_sdk::MAX_TEXT {
            return Err("输出过长");
        }
        if quoted {
            output.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else {
            if c.is_ascii_whitespace() {
                continue;
            }
            let closing = matches!(c, ']' | '}');
            let opened = matches!(prev, '[' | '{');
            if closing {
                depth -= 1;
            }
            if pretty {
                if prev == ':' {
                    output.push(' ');
                } else if prev == ',' || (opened != closing) {
                    output.push('\n');
                    output.push_str(&"  ".repeat(depth));
                }
            }
            if matches!(c, '[' | '{') {
                depth += 1;
            }
            quoted = c == '"';
            output.push(c);
        }
        prev = c;
    }
    Ok(output)
}

fn color(text: &str) -> Option<Vec<Suggestion>> {
    let (rgb, is_hex) = if let Some(hex) = text.strip_prefix('#') {
        if !matches!(hex.len(), 3 | 6) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut n = u32::from_str_radix(hex, 16).ok()?;
        if hex.len() == 3 {
            n = (((n & 0xf00) << 8) | ((n & 0xf0) << 4) | (n & 15)) * 17;
        }
        (n, true)
    } else {
        let parts = text.strip_suffix(')')?.split_once('(')?;
        if !parts.0.eq_ignore_ascii_case("rgb") {
            return None;
        }
        let mut values = parts.1.split(',');
        let mut n = 0;
        for _ in 0..3 {
            n = (n << 8) | u32::from(values.next()?.trim().parse::<u8>().ok()?);
        }
        if values.next().is_some() {
            return None;
        }
        (n, false)
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    let mut first = if is_hex {
        Suggestion::new("color", "RGB", format!("rgb({r}, {g}, {b})"))
    } else {
        Suggestion::new("color", "HEX", format!("#{rgb:06X}"))
    };
    first.swatch = Some(rgb);
    let [r, g, b] = [r, g, b].map(|c| f64::from(c) / 255.);
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let delta = high - low;
    let l = (high + low) / 2.;
    let (h, s) = if delta == 0. {
        (0., 0.)
    } else {
        let hue = if high == r {
            ((g - b) / delta).rem_euclid(6.)
        } else if high == g {
            (b - r) / delta + 2.
        } else {
            (r - g) / delta + 4.
        };
        (hue * 60., delta / (1. - (2. * l - 1.).abs()))
    };
    let mut second = Suggestion::new(
        "color",
        "HSL",
        format!(
            "hsl({}, {:.1}%, {:.1}%)",
            h.round() as u32 % 360,
            s * 100.,
            l * 100.
        ),
    );
    second.swatch = Some(rgb);
    Some(vec![first, second])
}

pub fn recognize(input: &str) -> Vec<Suggestion> {
    recognize_with_rates(input, &fx::BUNDLED)
}
pub fn recognize_with_rates(input: &str, rates: &fx::Rates) -> Vec<Suggestion> {
    let text = input.trim();
    if text.is_empty() || text.len() > 4096 {
        return vec![];
    }
    if let Some(row) = text::pattern(text) {
        return vec![row];
    }
    if text.starts_with("b64:") || text.starts_with("base64:") {
        return text::base64(text).into_iter().collect();
    }
    if let Some((n, from, to)) = units::quantity(text)
        && let Some(row) = units::convert(n, &from, to.as_deref())
            .or_else(|| rates.convert(n, &from, to.as_deref()))
    {
        return vec![row];
    }
    if let Some(row) = calendar::arithmetic(text, chrono::Local::now().date_naive())
        .or_else(|| calendar::cron(text, chrono::Local::now()))
    {
        return vec![row];
    }
    if let Some(rows) = color(text) {
        return rows;
    }
    if text.starts_with(['{', '[']) {
        return [
            ("json", "格式化 JSON", true),
            ("compact", "压缩 JSON", false),
        ]
        .into_iter()
        .filter_map(|(id, title, pretty)| {
            Some(Suggestion::new(id, title, json(text, pretty).ok()?))
        })
        .collect();
    }
    if text.parse::<std::net::IpAddr>().is_ok() {
        return vec![Suggestion::new("url", "在浏览器中打开", text.to_owned())];
    }
    if let Some((scheme, rest)) = text.split_once("://")
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.starts_with(['/', '?', '#'])
        && !rest.is_empty()
        && !text
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return vec![Suggestion::new("url", "在浏览器中打开", text.to_owned())];
    }
    let digits = text.trim_start_matches(['+', '-']);
    if matches!(digits.len(), 10 | 13)
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(time) = timestamp(text)
    {
        return vec![Suggestion::new("timestamp", "本地时间", time.local)];
    }
    if matches!(text.as_bytes().get(4), Some(b'-' | b'/'))
        && matches!(text.as_bytes().get(7), Some(b'-' | b'/'))
    {
        let Ok(time) = unix_time(text) else {
            return vec![];
        };
        let mut item = Suggestion::new("timestamp", "Unix 秒", time.seconds);
        item.alternate = Some(time.millis);
        return vec![item];
    }
    if let Some(row) = radix::convert(text) {
        return vec![row];
    }
    if let Ok(value) = calculate(text) {
        return vec![Suggestion::new("calc", "数学表达式求值", value)];
    }
    if let Some(row) = text::path(text).or_else(|| text::base64(text)) {
        return vec![row];
    }
    if text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        let (tool, title) = if text.contains('_') {
            ("camel", "驼峰命名")
        } else if text
            .as_bytes()
            .windows(2)
            .any(|p| p[0].is_ascii_lowercase() && p[1].is_ascii_uppercase())
        {
            ("snake", "下划线命名")
        } else {
            return vec![];
        };
        if let Some(value) = super::registry(None)
            .into_iter()
            .find(|c| c.matches(tool))
            .and_then(|c| c.run(text).ok())
        {
            return vec![Suggestion::new(tool, title, value)];
        }
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_format_preserves_strings_and_numbers() {
        let input = r#"{"z":"a , \" : ]","a":[{},true,null],"a":12345678901234567890.1234}"#;
        let pretty = json(input, true).unwrap();
        assert!(pretty.contains("\n  \"z\""));
        assert_eq!(json(&pretty, false).unwrap(), input);
    }
    #[test]
    fn dispatch() {
        for (q, tool, value) in [
            ("15*36+20", "calc", "560"),
            ("2023-11-15T06:13:20.123+08:00", "timestamp", "1700000000"),
            ("#abc", "color", "rgb(170, 187, 204)"),
            ("rgb(1, 2, 255)", "color", "#0102FF"),
            ("hello_world", "camel", "helloWorld"),
            ("helloWorld", "snake", "hello_world"),
            ("192.168.1.1", "url", "192.168.1.1"),
            ("https://example.org", "url", "https://example.org"),
        ] {
            let result = recognize(q);
            assert_eq!(result[0].tool, tool);
            assert_eq!(result[0].value, value);
        }
        assert_eq!(recognize("1700000000123")[0].tool, "timestamp");
        assert_eq!(recognize(r#"{ "n": 1 }"#)[1].value, r#"{"n":1}"#);
        assert_eq!(recognize("#f00")[1].value, "hsl(0, 100.0%, 50.0%)");
        for text in [
            "*.rs",
            "m*edge",
            "1/0",
            "a.txt",
            "https://",
            "file:///tmp/test",
            "abc",
            "rgb(500,0,0)",
        ] {
            assert!(recognize(text).is_empty(), "{text}");
        }
    }
}

#[cfg(test)]
mod extended_tests {
    use super::*;
    fn values(input: &str) -> (String, String) {
        let mut rows = recognize(input);
        assert_eq!(rows.len(), 1, "{input}");
        let row = &mut rows[0];
        let first = row.value.clone();
        row.toggle();
        (first, row.value.clone())
    }
    #[test]
    fn conversion() {
        assert_eq!(values("1024MB"), ("1 GB".into(), "1.024 GB".into()));
        assert_eq!(values("1 km to m").0, "1000 m");
        assert_eq!(values("32°F to C").0, "0 °C");
        assert_eq!(values("1公斤转克").0, "1000 g");
        assert_eq!(values("1024 MiB").0, "1 GiB");
        assert_eq!(values("100 USD").0, values("100 usd to cny").0);
        assert_eq!(values("100 USD").1, values("100 CNY").0);
        assert!(recognize("1 kg to m").is_empty());
        assert!(fx::Rates::parse("<Cube/>").is_none());
        assert!(
            fx::Rates::parse(&include_str!("eurofxref-daily.xml").replacen(
                "rate='",
                "rate='NaN",
                1
            ))
            .is_none()
        );
    }
    #[test]
    fn dates() {
        assert_eq!(values("2024-01-31+1个月").0, "2024-02-29");
        assert_eq!(values("2025-03-01 + 30d").0, "2025-03-31");
        assert_eq!(values("2024-03-01 - 2024-02-28").0, "2 天");
        assert!(!values("今天+30天").0.is_empty());
        let fixed = chrono::NaiveDate::from_ymd_opt(2025, 3, 1)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap();
        let mut cron = calendar::cron("0 9 * * 1-5", fixed).unwrap();
        assert_eq!(cron.value, "2025-03-03 09:00:00");
        cron.toggle();
        assert_eq!(cron.value, "2025-03-04 09:00:00");
        assert!(calendar::cron("*/0 * * * *", fixed).is_none());
    }
    #[test]
    fn formats() {
        assert_eq!(values("SGVsbG8=").0, "Hello");
        assert_eq!(values("5L2g5aW9").0, "你好");
        assert_eq!(values("b64: hello").0, "aGVsbG8=");
        assert_eq!(
            values(r"re: (\d+) @ ab12cd34"),
            ("12\n34".into(), "12".into())
        );
        assert!(recognize(r"re:^foo").is_empty());
        assert!(recognize("*.exe").is_empty());
        assert!(recognize("edge").is_empty());
        assert_eq!(values(r"C:\Users\test.txt").1, "C:/Users/test.txt");
    }
}
