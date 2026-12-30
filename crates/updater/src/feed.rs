use super::*;
pub use possu_core::release::*;
use std::{io::Read, time::Duration};
const URL: &str = "https://github.com/l-pig/Possu/releases/latest/download";
pub struct Source {
    local: Option<PathBuf>,
    agent: ureq::Agent,
}
impl Source {
    pub fn new(local: Option<PathBuf>) -> Self {
        #[allow(deprecated)]
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(std::sync::Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .max_redirects(6)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .into();
        Self { local, agent }
    }
    fn get(&self, name: &str) -> Result<Box<dyn Read>> {
        if let Some(dir) = &self.local {
            return Ok(Box::new(File::open(dir.join(name))?));
        }
        let response = self
            .agent
            .get(format!("{URL}/{name}"))
            .header("User-Agent", "Possu-Updater")
            .call()?;
        if response.status() != 200 {
            return Err(format!("更新服务器返回 {}", response.status()).into());
        }
        Ok(Box::new(response.into_body().into_reader()))
    }
    pub fn manifest(&self) -> Result<Vec<u8>> {
        let mut v = Vec::new();
        self.get(&format!("possu-{}.signed", channel()))?
            .take(MAX + 1)
            .read_to_end(&mut v)?;
        if v.len() > MAX as usize {
            return Err("清单过大".into());
        }
        Ok(v)
    }
    pub fn download(&self, b: &Blob, target: &Path) -> Result<()> {
        let mut input = self.get(&format!("{}.blob", b.sha256))?.take(b.size + 1);
        let mut out = File::create_new(target)?;
        if io::copy(&mut input, &mut out)? != b.size {
            return Err("下载长度不符".into());
        }
        out.sync_all()?;
        drop(out);
        if !matches_blob(target, b)? {
            return Err("下载文件的 SHA-256 不匹配".into());
        }
        Ok(())
    }
}
pub fn matches_blob(path: &Path, b: &Blob) -> Result<bool> {
    use sha2::{Digest, Sha256};
    if !path.try_exists()? {
        return Ok(false);
    }
    let mut f = File::open(path)?;
    if f.metadata()?.len() != b.size {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    io::copy(&mut f, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()) == b.sha256)
}
