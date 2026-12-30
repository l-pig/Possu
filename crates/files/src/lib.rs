#![cfg(windows)]
#![forbid(unsafe_code)]
//! File redirection checks and Windows shortcut inspection.
use std::fs;

#[cfg(not(feature = "links"))]
pub mod links {
    pub use possu_core::shell::{Shortcut, stored_shortcut as inspect};
    pub fn preview_target(path: &std::path::Path) -> Option<std::path::PathBuf> {
        let _file = possu_platform::metadata::open_local(path)?;
        target(path)
    }
    pub fn target(path: &std::path::Path) -> Option<std::path::PathBuf> {
        match inspect(path)? {
            Shortcut::Application(target) => target,
            _ => None,
        }
    }
}

#[cfg(feature = "links")]
pub use possu_platform::links;

pub use possu_platform::metadata::{Attributes, attributes};

pub fn redirected(metadata: &fs::Metadata) -> bool {
    attributes(metadata).redirected
}

pub fn size_label(bytes: u64) -> String {
    for (power, unit) in [(40, "TB"), (30, "GB"), (20, "MB"), (10, "KB")] {
        let scale = 1u64 << power;
        if bytes >= scale {
            return format!("{:.1} {unit}", bytes as f64 / scale as f64);
        }
    }
    format!("{bytes} B")
}
