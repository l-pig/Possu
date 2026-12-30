//! Bounded, read-only subset of MS-SHLLINK §§2.1–2.4. Opaque Shell objects,
//! network targets and strings requiring an ANSI code page go to the OS adapter.
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Folder,
    File,
    Application(Option<PathBuf>),
}
impl Shortcut {
    pub fn classify(target: PathBuf, args: Option<&[u16]>) -> Self {
        let ext = target.extension().unwrap_or_default();
        if ext.eq_ignore_ascii_case("exe") {
            let default = args.is_some_and(|a| super::default_launch(&target, a));
            Self::Application(default.then_some(target))
        } else if ["com", "bat", "cmd", "msc", "cpl", "url", "lnk"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
        {
            Self::Application(None)
        } else {
            Self::File
        }
    }
}

pub fn stored_shortcut(path: &Path) -> Option<Shortcut> {
    parse(&read_link(path)?)
}

/// Only return the default executable when there is no icon override.
pub fn icon_target(path: &Path) -> Option<PathBuf> {
    let data = read_link(path)?;
    if field(&data, 20)? & (0x40 | 0x4000) != 0 {
        return None;
    }
    match parse(&data)? {
        Shortcut::Application(target) => target,
        _ => None,
    }
}
/// Resolve explicit local icon resources without opening a Shell object.
/// The index selects an icon group, never executable code.
pub fn icon_location(path: &Path) -> Option<(PathBuf, i32)> {
    icon(&read_link(path)?)
}
fn read_link(path: &Path) -> Option<Vec<u8>> {
    const LIMIT: u64 = 1024 * 1024;
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 > LIMIT {
        return None;
    }
    Some(data)
}

const HEADER: [u8; 20] = [
    0x4c, 0, 0, 0, 1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
];
fn icon(data: &[u8]) -> Option<(PathBuf, i32)> {
    if !data.starts_with(&HEADER) {
        return None;
    }
    let flags = field(data, 20)?;
    if flags & 0x4000 != 0 {
        return None;
    }
    if flags & 0x40 == 0 {
        return match inspect(data, Purpose::Icon)? {
            Shortcut::Application(Some(path)) => Some((path, 0)),
            _ => None,
        };
    }
    let index = field(data, 56)? as i32;
    let mut rest = data.get(76..)?;
    if flags & 1 != 0 {
        rest = rest.get(2 + word(rest)?..)?;
    }
    if flags & 2 != 0 {
        let size = field(rest, 0)?;
        if size < 28 {
            return None;
        }
        rest = rest.get(size..)?;
    }
    let wide = flags & 128 != 0;
    for flag in [4, 8, 16, 32, 64] {
        if flags & flag == 0 {
            continue;
        }
        let len = word(rest)? * if wide { 2 } else { 1 };
        let raw = rest.get(2..2 + len)?;
        rest = rest.get(2 + len..)?;
        if flag != 64 {
            continue;
        }
        let path = if wide {
            let words: Vec<_> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect();
            String::from_utf16(&words).ok()?
        } else if raw.is_ascii() {
            std::str::from_utf8(raw).ok()?.to_owned()
        } else {
            return None;
        };
        if !path.as_bytes().first()?.is_ascii_alphabetic()
            || path.get(1..3) != Some(":\\")
            || path.contains(['\0', '%'])
        {
            return None;
        }
        return Some((path.into(), index));
    }
    None
}
fn word(data: &[u8]) -> Option<usize> {
    Some(u16::from_le_bytes(data.first_chunk().copied()?) as usize)
}
fn field(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?) as usize)
}
fn text(bytes: &[u8], unicode: bool) -> Option<String> {
    if unicode {
        let mut units = vec![];
        for pair in bytes.as_chunks::<2>().0.iter() {
            let v = u16::from_le_bytes(*pair);
            if v == 0 {
                return String::from_utf16(&units).ok();
            }
            units.push(v);
        }
        None
    } else {
        let data = &bytes[..bytes.iter().position(|&v| v == 0)?];
        data.is_ascii()
            .then(|| String::from_utf8_lossy(data).into_owned())
    }
}
enum Purpose {
    Search,
    Icon,
}

fn parse(data: &[u8]) -> Option<Shortcut> {
    inspect(data, Purpose::Search)
}

// Relative names can identify documents, but they are not trustworthy launch
// paths. Keep ambiguous targets and application aliases for the Shell fallback.
fn relative_document(flags: usize, mut rest: &[u8]) -> Option<Shortcut> {
    if flags & 0x88 != 0x88 {
        return None;
    }
    if flags & 4 != 0 {
        rest = rest.get(2 + 2 * word(rest)?..)?;
    }
    let bytes = rest.get(2..2 + 2 * word(rest)?)?;
    let units: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    let relative = String::from_utf16(&units).ok()?;
    let name = relative.rsplit(['\\', '/']).next()?;
    if name.is_empty() || relative.contains('\0') || !name.contains('.') {
        return None;
    }
    (Shortcut::classify(name.into(), None) == Shortcut::File).then_some(Shortcut::File)
}

fn inspect(data: &[u8], purpose: Purpose) -> Option<Shortcut> {
    let mut rest = data.get(76..)?;
    if !data.starts_with(&HEADER) {
        return None;
    }
    let flags = field(data, 20)?;
    if field(data, 24)? & 0x10 != 0 {
        return Some(Shortcut::Folder);
    }
    // Do not group links that override the stored path, require elevation
    // or use environment expansion / Windows Installer activation.
    if flags & (0x100 | 0x200 | 0x1000 | 0x02000000) != 0 {
        return None;
    }
    if flags & 1 != 0 {
        rest = rest.get(2 + word(rest)?..)?;
    }
    if flags & 2 == 0 {
        // A PIDL may identify an opaque Shell item instead of the relative name.
        return if flags & 1 == 0 {
            relative_document(flags, rest)
        } else {
            None
        };
    }
    let size = field(rest, 0)?;
    let info = rest.get(..size)?;
    rest = rest.get(size..)?;
    let header = field(info, 4)?;
    if !(header == 28 || header >= 36) || header > size || field(info, 8)? != 1 {
        return None;
    }
    let read = |ansi, wide| {
        let offset = if header >= 36 { field(info, wide)? } else { 0 };
        let pos = if offset != 0 {
            offset
        } else {
            field(info, ansi)?
        };
        if pos < header {
            return None;
        }
        text(info.get(pos..)?, offset != 0)
    };
    let Some(mut base) = read(16, 28) else {
        return relative_document(flags, rest);
    };
    if !base.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || base.get(1..3) != Some(":\\")
    {
        return None;
    }
    let suffix = read(24, 32)?;
    if !suffix.is_empty() {
        if !base.ends_with('\\') && !suffix.starts_with('\\') {
            base.push('\\');
        }
        base.push_str(&suffix);
    }
    let unicode = flags & 128 != 0;
    let mut args = vec![];
    if flags & 32 != 0 {
        for flag in [4, 8, 16, 32] {
            if flags & flag == 0 {
                continue;
            }
            let n = word(rest)? * if unicode { 2 } else { 1 };
            let value = rest.get(2..2 + n)?;
            rest = rest.get(2 + n..)?;
            if flag == 32 {
                if unicode {
                    args.extend(
                        value
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .copied()
                            .map(u16::from_le_bytes),
                    );
                } else {
                    args.extend(value.iter().map(|&b| u16::from(b)));
                }
            }
        }
    }
    // Arguments and elevation change launch identity, not the embedded icon.
    // Explicit icon overrides are handled before this point by icon().
    if matches!(purpose, Purpose::Icon) {
        return Some(Shortcut::classify(base.into(), Some(&[])));
    }
    // Preserve elevated launchers as distinct actions.
    Some(Shortcut::classify(
        base.into(),
        (flags & 0x2000 == 0).then_some(&args),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_icon_is_bounded_and_local() {
        let mut link = vec![0; 76];
        link[..20].copy_from_slice(&HEADER);
        link[20] = 0xc4;
        link[56..60].copy_from_slice(&(-12i32).to_le_bytes());
        link.extend([1, 0, 65, 0]);
        let path = r"D:\图标\icons.dll";
        let units: Vec<_> = path.encode_utf16().collect();
        link.extend((units.len() as u16).to_le_bytes());
        link.extend(units.into_iter().flat_map(u16::to_le_bytes));
        for n in 0..link.len() {
            assert_eq!(icon(&link[..n]), None);
        }
        assert_eq!(icon(&link), Some((path.into(), -12)));
        link[82] = b'\\';
        assert_eq!(icon(&link), None);
    }
    #[test]
    fn relative_documents_do_not_require_shell_resolution() {
        for (name, expected) in [
            (r"..\资料\报告.pdf", Some(Shortcut::File)),
            ("Tool.exe", None),
            ("folder", None),
            ("bad\0.doc", None),
        ] {
            let mut link = vec![0; 76];
            link[..20].copy_from_slice(&HEADER);
            link[20] = 0x88;
            link.extend((name.encode_utf16().count() as u16).to_le_bytes());
            link.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            assert_eq!(parse(&link), expected);
            assert_eq!(icon(&link), None);
            link.pop();
            assert_eq!(parse(&link), None);
        }
    }

    #[test]
    fn local_link_bounds_arguments_and_kind() {
        let mut data = vec![0; 76];
        data[0] = 76;
        data[4..7].copy_from_slice(&[1, 0x14, 2]);
        data[12] = 0xc0;
        data[19] = 0x46;
        data[20] = 2;
        let mut info = vec![0; 28];
        info[4] = 28;
        info[8] = 1;
        info[16] = 28;
        info.extend(b"C:\\Tools\\Demo.exe\0");
        info[24] = (info.len() - 1) as u8;
        info[0] = info.len() as u8;
        data.extend(info);
        for end in 0..data.len() {
            assert_eq!(parse(&data[..end]), None);
        }
        assert_eq!(
            parse(&data),
            Some(Shortcut::Application(Some(r"C:\Tools\Demo.exe".into())))
        );
        assert_eq!(icon(&data), Some((r"C:\Tools\Demo.exe".into(), 0)));
        data[20..24].copy_from_slice(&0x2002u32.to_le_bytes());
        assert_eq!(parse(&data), Some(Shortcut::Application(None)));
        assert_eq!(icon(&data), Some((r"C:\Tools\Demo.exe".into(), 0)));
        for flags in [0x42u32, 0x4002] {
            data[20..24].copy_from_slice(&flags.to_le_bytes());
            assert_eq!(icon(&data), None);
            assert!(matches!(parse(&data), Some(Shortcut::Application(Some(_)))));
        }
        data[20..24].copy_from_slice(&2u32.to_le_bytes());
        data[20] |= 32;
        assert_eq!(parse(&data), None);
        data.extend([2, 0, b'-', b'x']);
        assert_eq!(parse(&data), Some(Shortcut::Application(None)));
        assert_eq!(icon(&data), Some((r"C:\Tools\Demo.exe".into(), 0)));
        data[24] = 16;
        assert_eq!(parse(&data), Some(Shortcut::Folder));
        data[24] = 0;
        data[76..80].fill(255);
        assert_eq!(parse(&data), None);
    }
}
