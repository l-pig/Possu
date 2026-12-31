//! Writable state is separate from installer-managed files.
use std::path::PathBuf;

pub use possu_platform_windows::paths::{config_dir, pinned_apps};

pub fn index_cache() -> Option<PathBuf> {
    let base = config_dir()?;
    Some(base.join("Index"))
}

#[test]
fn paths_are_absolute_and_preserve_names() {
    if let Some(path) = index_cache() {
        assert!(path.is_absolute() && path.ends_with("Index"));
        assert_eq!(path.parent(), config_dir().as_deref());
    }
}

#[cfg(feature = "update-path")]
pub use possu_platform_windows::paths::index_service_dir;
