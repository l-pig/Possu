//! File launch policy and straight-alpha reconstruction for shell icons.
use std::path::Path;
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

pub fn icon_rgba(mut rgba: Vec<u8>, white: &[u8]) -> Option<Vec<u8>> {
    if rgba.len() != white.len() || !rgba.len().is_multiple_of(4) {
        return None;
    }
    for (p, w) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(white.as_chunks::<4>().0)
    {
        let a = 255 - w[1].saturating_sub(p[1]);
        p.swap(0, 2);
        p[3] = a;
        if a != 0 {
            for v in &mut p[..3] {
                *v = ((u32::from(*v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
            }
        }
    }
    rgba.as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] != 0)
        .then_some(rgba)
}
#[test]
fn transparent_and_opaque_pixels() {
    assert_eq!(icon_rgba(vec![0; 4], &[255; 4]), None);
    assert_eq!(
        icon_rgba(vec![1, 2, 3, 0], &[1, 2, 3, 0]),
        Some(vec![3, 2, 1, 255])
    );
    assert_eq!(
        icon_rgba(vec![0, 0, 128, 0], &[127, 127, 255, 0]),
        Some(vec![255, 0, 0, 128])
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
