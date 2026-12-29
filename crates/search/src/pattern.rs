//! Explicit pattern prefixes consume the remainder verbatim, including spaces.
//! Never lowercase a regex or rewrite its backslashes as Windows separators.
use regex::{Regex, RegexBuilder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMode {
    Text,
    Wildcard,
    Regex,
    SimilarApp,
}

pub(super) fn split(input: &str) -> (&str, SearchMode, &str) {
    let mut rest = input.trim_start();
    while let Some((key, tail)) = rest.split_once(':') {
        let mode = if key.eq_ignore_ascii_case("regex") || key.eq_ignore_ascii_case("re") {
            SearchMode::Regex
        } else if key.eq_ignore_ascii_case("glob") {
            SearchMode::Wildcard
        } else if key.eq_ignore_ascii_case("file") || key.eq_ignore_ascii_case("folder") {
            rest = tail.trim_start();
            continue;
        } else if key.eq_ignore_ascii_case("ext") {
            rest = tail
                .split_once(char::is_whitespace)
                .map_or("", |(_, s)| s.trim_start());
            continue;
        } else {
            break;
        };
        return (&input[..input.len() - rest.len()], mode, tail.trim_start());
    }
    (input, SearchMode::Text, "")
}

pub(super) fn compile(pattern: &str, mode: SearchMode) -> Result<Regex, &'static str> {
    if pattern.is_empty() {
        return Err(if mode == SearchMode::Regex {
            "请输入正则表达式"
        } else {
            "请输入通配符表达式"
        });
    }
    if pattern.len() > 8192 {
        return Err("搜索表达式过长，请缩短后重试");
    }
    let glob = mode == SearchMode::Wildcard;
    let source = if glob {
        let escaped = regex::escape(pattern)
            .replace(r"\*", ".*")
            .replace(r"\?", ".");
        format!(r"\A{escaped}\z")
    } else {
        pattern.to_owned()
    };
    RegexBuilder::new(&source)
        .case_insensitive(true)
        .dot_matches_new_line(glob)
        .size_limit(2 << 20)
        .dfa_size_limit(2 << 20)
        .build()
        .map_err(|err| match err {
            regex::Error::CompiledTooBig(_) => "搜索表达式过于复杂，请简化后重试",
            regex::Error::Syntax(reason) if reason.contains("unclosed group") => {
                "正则表达式有误，缺少右括号 )"
            }
            regex::Error::Syntax(reason) if reason.contains("unclosed character class") => {
                "正则表达式有误，缺少右方括号 ]"
            }
            regex::Error::Syntax(reason) if reason.contains("unclosed counted repetition") => {
                "正则表达式有误，请检查重复次数"
            }
            regex::Error::Syntax(reason) if reason.contains("look-around") => {
                "正则表达式不支持前瞻或后顾断言"
            }
            regex::Error::Syntax(reason) if reason.contains("backreferences") => {
                "正则表达式不支持反向引用"
            }
            _ => "正则表达式无效，请检查括号、转义符和重复次数",
        })
}

// A bare suffix with one mistyped character may still identify an application.
// Strict glob: and regex: expressions never use this fallback.
pub(super) fn near_suffix(stem: &str, suffix: &str) -> bool {
    let mut chars = stem.chars().rev();
    let mut changed = false;
    for expected in suffix.chars().rev() {
        let Some(actual) = chars.next() else {
            return false;
        };
        if actual != expected {
            if changed || !actual.is_alphanumeric() {
                return false;
            }
            changed = true;
        }
    }
    changed
}
