//! File launch policy and straight-alpha reconstruction for shell icons.
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};
pub const ICON_SIDE: u32 = 32;
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum IconKey {
    App(PathBuf),
    File(OsString),
    Folder,
}

mod shortcut;
pub use shortcut::{Shortcut, icon_location, icon_target, stored_shortcut};

// Edge adds a different attribution flag to each standard launcher.
// The standard taskbar pin can also explicitly name the Default profile.
// Keep named profiles, app mode, URLs and private sessions distinct.
pub fn default_launch(exe: &Path, args: &[u16]) -> bool {
    if args.is_empty() {
        return true;
    }
    exe.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("msedge.exe"))
        && [
            "--source-shortcut-location=desktop",
            "--source-shortcut-location=start-menu",
            "--source-shortcut-location=taskbar",
            "--profile-directory=Default --source-shortcut-location=taskbar",
        ]
        .iter()
        .any(|flag| args.iter().copied().eq(flag.encode_utf16()))
}

/// Shell image factories supply premultiplied RGBA. CPUI expects straight alpha.
pub fn straight_icon(mut rgba: Vec<u8>) -> Option<Vec<u8>> {
    if rgba.len() != (ICON_SIDE * ICON_SIDE * 4) as usize {
        return None;
    }
    let mut visible = false;
    for [r, g, b, a] in rgba.as_chunks_mut::<4>().0 {
        if *a == 0 {
            continue;
        }
        visible = true;
        if *a != 255 {
            let alpha = u32::from(*a);
            for v in [r, g, b] {
                *v = ((u32::from(*v) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    visible.then_some(rgba)
}
#[test]
fn transparent_and_opaque_pixels() {
    let mut icon = vec![0; (ICON_SIDE * ICON_SIDE * 4) as usize];
    assert!(straight_icon(icon.clone()).is_none());
    assert!(straight_icon(vec![1; 4]).is_none());
    icon[..8].copy_from_slice(&[1, 2, 3, 255, 128, 0, 0, 128]);
    assert_eq!(
        &straight_icon(icon).unwrap()[..8],
        &[1, 2, 3, 255, 255, 0, 0, 128]
    );
}
#[test]
fn edge_launch_sources_do_not_merge_distinct_modes() {
    let edge = Path::new("Browser/msedge.exe");
    let accepts =
        |path: &Path, arg: &str| default_launch(path, &arg.encode_utf16().collect::<Vec<_>>());
    assert!(accepts(
        edge,
        "--profile-directory=Default --source-shortcut-location=taskbar"
    ));
    assert!(!accepts(
        edge,
        "--profile-directory=Work --source-shortcut-location=taskbar"
    ));
    assert!(!accepts(edge, "--profile-directory=Default"));
    for source in ["desktop", "start-menu", "taskbar"] {
        let flag = format!("--source-shortcut-location={source}");
        assert!(accepts(edge, &flag));
        assert!(!accepts(Path::new("other.exe"), &flag));
        for extra in [
            "--profile-directory=Work",
            "--inprivate",
            "https://example.org",
            "--app-id=test",
        ] {
            assert!(!accepts(edge, &format!("{flag} {extra}")));
        }
    }
}
