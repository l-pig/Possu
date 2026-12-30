//! Development builds embed the same assets that the installer deploys separately.
#[cfg(not(feature = "distribution"))]
#[macro_export]
macro_rules! asset {
    ($source:expr) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $source)) as &'static [u8]
    };
}

#[cfg(feature = "distribution")]
#[macro_export]
macro_rules! asset {
    ($source:expr) => {
        $crate::resources::bytes($source)
    };
}

#[macro_export]
macro_rules! asset_text {
    ($source:expr) => {
        std::str::from_utf8($crate::asset!($source)).expect("UTF-8 asset")
    };
}

#[cfg(feature = "distribution")]
pub use installed::*;

#[cfg(feature = "distribution")]
mod installed {
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        fs,
        path::{Path, PathBuf},
        sync::OnceLock,
    };
    const FILES: &[(&str, &str, usize, [u8; 32])] =
        include!(concat!(env!("OUT_DIR"), "/assets.rs"));
    type Asset = Box<dyn AsRef<[u8]> + Send + Sync>;
    type Mapper = fn(&Path, usize) -> Option<Asset>;
    type Assets = HashMap<&'static str, Asset>;
    static MAPPER: OnceLock<Mapper> = OnceLock::new();

    // Register before tray startup so delayed desktop initialization uses the same loader.
    pub fn set_mapper(mapper: Mapper) {
        MAPPER
            .set(mapper)
            .expect("resource mapper already registered");
    }

    static DATA: OnceLock<Assets> = OnceLock::new();
    static RELEASE: OnceLock<Option<crate::release::Release>> = OnceLock::new();
    fn manifest() -> Option<&'static crate::release::Release> {
        use crate::release::*;
        RELEASE
            .get_or_init(|| {
                parse(&read_manifest(&root()?.join(INSTALLED)).ok()?, &key().ok()?).ok()
            })
            .as_ref()
    }
    pub fn version() -> &'static str {
        manifest()
            .map(|m| m.version.as_str())
            .unwrap_or(env!("CARGO_PKG_VERSION"))
    }
    const TRAY: &str = "assets/tray.rgba";
    static TRAY_ICON: OnceLock<Asset> = OnceLock::new();

    pub fn root() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let bin = exe.parent()?;
        if !bin.file_name()?.eq_ignore_ascii_case("bin") {
            return None;
        }
        Some(bin.parent()?.to_owned())
    }

    // Validate the same bytes the renderers consume, including cursor offsets and SVG data.
    fn read(root: &Path, dest: &str, mut size: usize, mut hash: [u8; 32]) -> Option<Asset> {
        if option_env!("POSSU_UPDATE_PUBLIC").is_some() {
            let blob = manifest()?.files.get(dest)?;
            size = blob.size as usize;
            hex::decode_to_slice(&blob.sha256, &mut hash).ok()?;
        }
        let path = root.join(dest);
        let data = MAPPER
            .get()
            .filter(|_| size >= 64 * 1024)
            .and_then(|map| map(&path, size))
            .or_else(|| read_owned(&path, size))?;
        let bytes = data.as_ref().as_ref();
        (bytes.len() == size && Sha256::digest(bytes)[..] == hash).then_some(data)
    }

    fn read_owned(path: &Path, size: usize) -> Option<Asset> {
        use std::io::Read;
        let file = fs::File::open(path).ok()?;
        if file.metadata().ok()?.len() != size as u64 {
            return None;
        }
        let mut data = vec![0; size];
        file.take(size as u64).read_exact(&mut data).ok()?;
        Some(Box::new(data))
    }

    // The standby process needs the notification icon, but no fonts or editor assets.
    pub fn initialize_tray() -> Result<(), &'static str> {
        if TRAY_ICON.get().is_none() {
            let root = root().ok_or("bin/possu.exe")?;
            let &(_, dest, len, hash) = FILES.iter().find(|f| f.0 == TRAY).ok_or(TRAY)?;
            let icon = read(&root, dest, len, hash).ok_or(dest)?;
            let _ = TRAY_ICON.set(icon);
        }
        Ok(())
    }

    pub fn initialize() -> Result<(), &'static str> {
        if DATA.get().is_some() {
            return Ok(());
        }
        let root = root().ok_or("bin/possu.exe")?;
        initialize_tray()?;
        let mut assets = Assets::with_capacity(FILES.len());
        for &(source, dest, len, hash) in FILES {
            if source == TRAY {
                continue;
            }
            let data = read(&root, dest, len, hash).ok_or(dest)?;
            assets.insert(source, data);
        }
        let _ = DATA.set(assets);
        Ok(())
    }
    pub fn bytes(source: &str) -> &'static [u8] {
        if source == TRAY {
            return TRAY_ICON
                .get()
                .expect("initialize tray icon")
                .as_ref()
                .as_ref();
        }
        DATA.get()
            .expect("initialize Possu resources before rendering")[source]
            .as_ref()
            .as_ref()
    }
}

#[cfg(not(feature = "distribution"))]
pub fn root() -> Option<std::path::PathBuf> {
    None
}

#[cfg(not(feature = "distribution"))]
pub fn initialize() -> Result<(), &'static str> {
    Ok(())
}

#[cfg(not(feature = "distribution"))]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
