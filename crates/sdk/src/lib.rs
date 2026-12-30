//! Possu text extension API v1.
#![forbid(unsafe_code)]
use serde::Deserialize;
use std::collections::HashSet;

pub const MAX_TEXT: usize = 65536;
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub api: u32,
    pub kind: Kind,
    pub permissions: Vec<String>,
    pub commands: Vec<Command>,
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Declarative,
    Wasm,
}
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub entries: Vec<String>,
    pub action: String,
}
fn identifier(id: &str) -> bool {
    id.len() <= 96
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}
impl Manifest {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        if data.len() > 32768 {
            return Err("manifest too large".into());
        }
        let m: Self = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        if m.api != 1
            || !identifier(&m.id)
            || !m.id.contains('.')
            || m.id.starts_with("possu.")
            || !m.permissions.is_empty()
            || !(1..=16).contains(&m.commands.len())
            || m.version.split('.').count() != 3
            || !m.version.split('.').all(|n| n.parse::<u32>().is_ok())
        {
            return Err("invalid id, version, permissions or API".into());
        }
        let mut ids = HashSet::new();
        for c in &m.commands {
            if !identifier(&c.id)
                || !c.id.starts_with(&format!("{}.", m.id))
                || !ids.insert(&c.id)
                || c.entries != ["search"]
                || c.title.trim().is_empty()
                || c.title.len() > 96
                || c.title.chars().any(char::is_control)
                || c.aliases.len() > 8
                || c.aliases.iter().any(|s| !identifier(s))
                || !matches!(
                    (&m.kind, c.action.as_str()),
                    (Kind::Declarative, "text.uppercase" | "text.lowercase")
                        | (Kind::Wasm, "transform")
                )
            {
                return Err("invalid command or action".into());
            }
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permissions_and_namespace() {
        let sample = include_str!("../../../examples/uppercase/plugin.json");
        assert!(Manifest::parse(sample.as_bytes()).is_ok());
        for bad in [
            sample.replace("org.example", "possu"),
            sample.replace("[]", "[\"clipboard\"]"),
            sample.replace("text.uppercase", "shell.exec"),
            sample.replace("text.upper", "other.upper"),
            sample.replace("search", "background"),
        ] {
            assert!(Manifest::parse(bad.as_bytes()).is_err(), "{bad}")
        }
    }
}
