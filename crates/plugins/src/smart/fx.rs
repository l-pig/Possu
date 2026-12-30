use super::Suggestion;
use chrono::NaiveDate;
use quick_xml::{Reader, events::Event};
use std::{collections::HashMap, sync::LazyLock};

pub static BUNDLED: LazyLock<Rates> = LazyLock::new(|| {
    Rates::parse(possu_core::asset_text!(
        "crates/plugins/src/eurofxref-daily.xml"
    ))
    .expect("embedded ECB reference rates")
});
pub struct Rates {
    pub date: NaiveDate,
    values: HashMap<String, f64>,
}
impl Rates {
    pub fn parse(xml: &str) -> Option<Self> {
        let mut reader = Reader::from_str(xml);
        let mut values = HashMap::from([("EUR".to_owned(), 1.)]);
        let mut date = None;
        loop {
            match reader.read_event().ok()? {
                Event::Start(tag) if tag.local_name().as_ref() == b"Cube" => {
                    if let Some(d) = tag.try_get_attribute("time").ok()? {
                        if date.is_some() {
                            return None;
                        }
                        date = Some(
                            std::str::from_utf8(&d.value)
                                .ok()?
                                .parse::<NaiveDate>()
                                .ok()?,
                        );
                    }
                }
                Event::Empty(tag) if tag.local_name().as_ref() == b"Cube" => {
                    let code = tag.try_get_attribute("currency").ok()??;
                    let rate = tag.try_get_attribute("rate").ok()??;
                    let key = std::str::from_utf8(&code.value).ok()?;
                    let val = std::str::from_utf8(&rate.value).ok()?.parse::<f64>().ok()?;
                    if date.is_none()
                        || key.len() != 3
                        || !key.bytes().all(|b| b.is_ascii_uppercase())
                        || !val.is_finite()
                        || val <= 0.
                        || values.insert(key.to_owned(), val).is_some()
                    {
                        return None;
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if !values.contains_key("USD") || !values.contains_key("CNY") {
            return None;
        }
        Some(Self {
            date: date?,
            values,
        })
    }
    pub(super) fn convert(&self, amount: f64, src: &str, dst: Option<&str>) -> Option<Suggestion> {
        let code = |s: &str| match s {
            "人民币" | "元" | "rmb" => "CNY".into(),
            "美元" | "美金" => "USD".into(),
            "欧元" => "EUR".into(),
            "日元" => "JPY".into(),
            "英镑" => "GBP".into(),
            _ => s.to_ascii_uppercase(),
        };
        let from = code(src);
        let to = dst.map(code).unwrap_or_else(|| {
            if from == "CNY" {
                "USD".into()
            } else {
                "CNY".into()
            }
        });
        if from == to {
            return None;
        }
        let mut rows = vec![];
        for (a, b) in [(&from, &to), (&to, &from)] {
            let result = amount * self.values.get(b)? / self.values.get(a)?;
            if !result.is_finite() {
                return None;
            }
            rows.push((
                format!("{result:.2} {b}"),
                format!("{amount} {a} · 参考汇率 · ECB · {}", self.date),
            ));
        }
        Suggestion::choices("fx", "汇率换算", "切换方向", rows)
    }
}
