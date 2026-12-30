//! Signed Windows release metadata shared by the installer client and the launcher.
use semver::Version;
use std::{fs::File, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use ring::signature;
use serde::Deserialize;
use std::{collections::HashSet, io::Read};

pub const MAX: u64 = 1024 * 1024;
pub const APP: &str = "bin/possu.exe";
pub const UPDATER: &str = "PossuUpdate.exe";
pub const INSTALLED: &str = "release.signed";

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blob {
    pub size: u64,
    pub sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub version: String,
    pub installer: Blob,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    schema: u32,
    channel: String,
    pub version: String,
    pub files: std::collections::BTreeMap<String, Blob>,
    pub service: Option<Service>,
}
pub fn channel() -> &'static str {
    option_env!("POSSU_UPDATE_CHANNEL").unwrap_or("stable")
}
pub fn key() -> Result<Vec<u8>> {
    Ok(hex::decode(
        option_env!("POSSU_UPDATE_PUBLIC").ok_or("缺少构建公钥")?,
    )?)
}

fn allowed(name: &str) -> bool {
    if matches!(name, APP | UPDATER) {
        return true;
    }
    if !matches!(
        name.split_once('/'),
        Some(("resources" | "licenses" | "fonts", _))
    ) || name.len() > 180
    {
        return false;
    }
    name.split('/').all(|part| {
        let stem = part.split('.').next().unwrap().to_ascii_uppercase();
        !stem.is_empty()
            && !part.ends_with('.')
            && !matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN")
            && !(stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit())
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
    })
}
pub fn parse(raw: &[u8], public: &[u8]) -> Result<Release> {
    let (sig, msg) = raw.split_at_checked(64).ok_or("清单被截断")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, public)
        .verify(msg, sig)
        .map_err(|_| "更新签名不匹配")?;
    let m: Release = serde_json::from_slice(msg)?;
    if m.schema != 1
        || m.channel != channel()
        || m.files.len() > 4096
        || !m.files.contains_key(APP)
        || !m.files.contains_key(UPDATER)
    {
        return Err("更新清单与当前安装不兼容".into());
    }
    Version::parse(&m.version)?;
    if let Some(s) = &m.service {
        Version::parse(&s.version)?;
        if !matches!(channel(), "stable" | "index") {
            return Err("不适用的服务更新".into());
        }
    }
    let mut paths = HashSet::new();
    for name in m.files.keys() {
        if !allowed(name) || !paths.insert(name.to_ascii_lowercase()) {
            return Err(format!("不安全的更新路径 {name}").into());
        }
    }
    let mut total = 0;
    for b in m
        .files
        .values()
        .chain(m.service.iter().map(|s| &s.installer))
    {
        if b.sha256.len() != 64
            || !b
                .sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            || b.size > 256 * MAX
        {
            return Err("文件校验信息无效".into());
        }
        total += b.size;
    }
    if total > 1024 * MAX {
        return Err("更新包超出大小限制".into());
    }
    Ok(m)
}
pub fn read_manifest(path: &Path) -> Result<Vec<u8>> {
    let mut v = Vec::new();
    File::open(path)?.take(MAX + 1).read_to_end(&mut v)?;
    if v.len() > MAX as usize {
        return Err("清单过大".into());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowlist() {
        for name in [
            "UserData/token",
            "bin/other.exe",
            "resources/../x",
            "fonts//x",
            "licenses/con.txt",
            "resources/a:b",
            "fonts/COM1.x",
            "fonts/a.",
            "resources/a\\b",
            "/bin/possu.exe",
        ] {
            assert!(!allowed(name), "{name}")
        }
        assert!(allowed("resources/icons/tray.rgba"))
    }
}
