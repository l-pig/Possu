use super::Suggestion;
use base64::{Engine as _, engine::general_purpose as b64};

pub(super) fn base64(input: &str) -> Option<Suggestion> {
    let explicit = input
        .strip_prefix("b64:")
        .or_else(|| input.strip_prefix("base64:"));
    let text = explicit.unwrap_or(input).trim();
    if text.is_empty() || (explicit.is_none() && text.len() < 4) {
        return None;
    }
    let decoded = [
        b64::STANDARD,
        b64::STANDARD_NO_PAD,
        b64::URL_SAFE,
        b64::URL_SAFE_NO_PAD,
    ]
    .iter()
    .find_map(|e| e.decode(text).ok())
    .and_then(|v| String::from_utf8(v).ok())
    .filter(|s| {
        !s.trim().is_empty()
            && s.chars()
                .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
    });
    let mut rows = vec![];
    if let Some(value) = decoded {
        rows.push((value, "Base64 → UTF-8 文本".into()));
    } else if explicit.is_none() {
        return None;
    }
    rows.push((b64::STANDARD.encode(text), "UTF-8 文本 → Base64".into()));
    if rows.len() == 1 {
        rows.push((text.into(), "原文".into()));
    }
    Suggestion::choices("b64", "Base64", "切换编解码", rows)
}

pub(super) fn pattern(text: &str) -> Option<Suggestion> {
    let input = text
        .strip_prefix("regex:")
        .or_else(|| text.strip_prefix("re:"))
        .unwrap_or(text);
    let (pat, sample) = input.split_once(" @ ")?;
    let pat = pat.trim();
    let pat = pat
        .strip_prefix('/')
        .and_then(|v| v.strip_suffix('/'))
        .unwrap_or(pat);
    if pat.is_empty() || pat.len() > 512 || sample.is_empty() {
        return None;
    }
    let regex = regex::RegexBuilder::new(pat)
        .size_limit(512 * 1024)
        .dfa_size_limit(512 * 1024)
        .build()
        .ok()?;
    let mut hits = regex.find_iter(sample).take(101).collect::<Vec<_>>();
    let count = if hits.len() > 100 {
        hits.truncate(100);
        "前 100 项".into()
    } else {
        format!("{} 项", hits.len())
    };
    let mut rows = vec![];
    if let Some(first) = hits.first() {
        let all = hits
            .iter()
            .map(|m| m.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let value = if all.trim().is_empty() {
            format!("零宽匹配 · {count}")
        } else {
            all
        };
        rows.push((value, format!("全局匹配 · {count} · /{pat}/")));
        if !first.is_empty() {
            rows.push((
                first.as_str().into(),
                format!("首项 · 字节位置 {}–{}", first.start(), first.end()),
            ));
        }
        if let Some(caps) = regex.captures(sample) {
            for (i, group) in caps.iter().enumerate().skip(1).take(12) {
                if let Some(m) = group.filter(|m| !m.is_empty()) {
                    rows.push((m.as_str().into(), format!("首项 · 捕获组 {i}")));
                }
            }
        }
    } else {
        rows.push(("未匹配".into(), format!("0 项 · /{pat}/")));
    }
    Suggestion::choices("regex", "正则测试", "切换匹配", rows)
}

pub(super) fn path(input: &str) -> Option<Suggestion> {
    let path = input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(input);
    let drive = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.get(1..3).is_some_and(|s| matches!(s, ":\\" | ":/"));
    if !(drive || path.starts_with("\\\\") || path.starts_with('/'))
        || path.contains(['*', '?', '\n', '\r', '\0'])
    {
        return None;
    }
    let slash = path.replace('\\', "/");
    let win = slash.replace('/', "\\");
    let mut rows = if drive || path.starts_with("\\\\") {
        vec![
            (win, "Windows 路径".into()),
            (slash.clone(), "正斜杠路径".into()),
        ]
    } else {
        vec![
            (path.to_owned(), "本地路径".into()),
            (win, "反斜杠路径".into()),
        ]
    };
    if let Some((parent, name)) = slash.trim_end_matches('/').rsplit_once('/') {
        let parent = if parent.is_empty() || parent.ends_with(':') {
            format!("{parent}/")
        } else {
            parent.to_owned()
        };
        rows.push((
            if drive || path.starts_with("\\\\") {
                parent.replace('/', "\\")
            } else {
                parent
            },
            "父目录".into(),
        ));
        rows.push((name.into(), "文件名".into()));
    }
    Suggestion::choices("path", "路径操作", "切换路径", rows)
}
