pub use possu_clipboard::{
    Content, Image, Item, System, copy, copy_content, history, matching, set_recording,
};
pub use possu_clipboard::{MAX_BYTES, MAX_FILES, MAX_ITEMS, restore, snapshot};
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct PasteTarget {
    window: u64,
    owner: u32,
}
impl PasteTarget {
    pub fn is_empty(self) -> bool {
        self.window == 0
    }
}
fn stable_target(mut read: impl FnMut() -> Option<(u64, u32)>) -> PasteTarget {
    if let Some((window, owner)) = read()
        && window != 0
        && owner != 0
        && owner != std::process::id()
        && read() == Some((window, owner))
    {
        PasteTarget { window, owner }
    } else {
        PasteTarget::default()
    }
}

#[cfg(feature = "desktop")]
use possu_platform_windows::clipboard::foreground;
#[cfg(not(feature = "desktop"))]
fn foreground() -> Option<(u64, u32)> {
    None
}

/// Without a reliable foreground identity the palette offers copy only.
pub fn paste_target() -> PasteTarget {
    stable_target(foreground)
}

#[cfg(not(feature = "desktop"))]
pub fn paste(_: PasteTarget) {}

#[cfg(feature = "desktop")]
pub fn paste(target: PasteTarget) {
    if target.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if paste_target() == target {
            possu_platform_windows::clipboard::paste_if_focused((target.window, target.owner));
        }
    });
}
#[test]
fn paste_requires_stable_foreground() {
    let pid = std::process::id();
    let other = pid + 1;
    assert!(stable_target(|| Some((1, pid))).is_empty());
    assert!(stable_target(|| Some((0, other))).is_empty());
    assert!(stable_target(|| Some((1, 0))).is_empty());
    assert!(!stable_target(|| Some((1, other))).is_empty());
    for changed in [None, Some((2, other)), Some((1, other + 1))] {
        let mut reads = [Some((1, other)), changed].into_iter();
        assert!(stable_target(|| reads.next().unwrap()).is_empty());
    }
}
use possu_platform_windows::paths as platform;
use std::{
    collections::HashSet,
    io::{self, Read, Write},
    path::Path,
};
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u64).to_le_bytes());
    out.extend(bytes);
}
fn number(input: &mut &[u8]) -> io::Result<usize> {
    let mut b = [0; 8];
    input.read_exact(&mut b)?;
    usize::try_from(u64::from_le_bytes(b)).map_err(|_| invalid())
}
fn take<'a>(input: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let n = number(input)?;
    let (bytes, tail) = input.split_at_checked(n).ok_or_else(invalid)?;
    *input = tail;
    Ok(bytes)
}

pub fn encode_entries(out: &mut Vec<u8>, entries: &[Item], clips: &HashSet<String>) {
    out.extend((entries.len() as u64).to_le_bytes());
    for item in entries {
        put(out, item.id.as_bytes());
        put(out, item.time.as_bytes());
        out.push(clips.contains(&item.id) as u8);
        match &item.content {
            Content::Text(text) => {
                out.push(0);
                put(out, text.as_bytes());
            }
            Content::Image(image) => {
                out.push(1);
                out.extend(u64::from(image.width).to_le_bytes());
                out.extend(u64::from(image.height).to_le_bytes());
                put(out, &image.rgba);
            }
            Content::Files(paths) => {
                out.push(2);
                out.extend((paths.len() as u64).to_le_bytes());
                for path in paths {
                    put(out, &platform::encode_path(path));
                }
            }
        }
    }
}
pub fn decode_entries(mut input: &[u8]) -> io::Result<(Vec<Item>, HashSet<String>)> {
    let mut clips = HashSet::new();
    let count = number(&mut input)?;
    if count > MAX_ITEMS {
        return Err(invalid());
    }
    let mut entries = Vec::with_capacity(count);
    let mut remaining = MAX_BYTES;
    for _ in 0..count {
        let id = std::str::from_utf8(take(&mut input)?)
            .map_err(|_| invalid())?
            .to_owned();
        let time = std::str::from_utf8(take(&mut input)?)
            .map_err(|_| invalid())?
            .to_owned();
        let mut flags = [0; 2];
        input.read_exact(&mut flags)?;
        if flags[0] == 1 {
            clips.insert(id.clone());
        }
        let content = match flags[1] {
            0 => Content::Text(
                std::str::from_utf8(take(&mut input)?)
                    .map_err(|_| invalid())?
                    .to_owned(),
            ),
            1 => {
                let width = number(&mut input)?.try_into().map_err(|_| invalid())?;
                let height = number(&mut input)?.try_into().map_err(|_| invalid())?;
                Content::image(width, height, take(&mut input)?.to_vec()).ok_or_else(invalid)?
            }
            2 => {
                let n = number(&mut input)?;
                if n > MAX_FILES {
                    return Err(invalid());
                }
                let mut paths = Vec::with_capacity(n);
                for _ in 0..n {
                    paths.push(platform::decode_path(take(&mut input)?)?);
                }
                Content::Files(paths)
            }
            _ => return Err(invalid()),
        };
        if !content.valid() {
            return Err(invalid());
        }
        remaining = remaining.checked_sub(content.bytes()).ok_or_else(invalid)?;
        entries.push(Item {
            id,
            time,
            source: "Possu".into(),
            content,
        });
    }
    if !input.is_empty() {
        return Err(invalid());
    }
    Ok((entries, clips))
}
const MAGIC: &[u8] = b"PossuFavorites01";
pub fn read_favorites(dir: &Path) -> io::Result<Vec<Item>> {
    let path = dir.join("Favorites.bin");
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let max = 2 * MAX_BYTES + 1024 * 1024;
    let mut bytes = vec![];
    (&mut file).take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(invalid());
    }
    let (items, _) = decode_entries(bytes.strip_prefix(MAGIC).ok_or_else(invalid)?)?;
    Ok(items)
}

pub fn save_favorites(dir: &Path, items: &[Item]) -> io::Result<()> {
    if items.len() > MAX_ITEMS
        || items.iter().any(|i| !i.content.valid())
        || items.iter().map(|i| i.content.bytes()).sum::<usize>() > MAX_BYTES
    {
        return Err(invalid());
    }
    std::fs::create_dir_all(dir)?;
    let mut data = MAGIC.to_vec();
    encode_entries(&mut data, items, &HashSet::new());
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join("Favorites.bin"))
        .map_err(|e| e.error)?;
    Ok(())
}

#[test]
fn favorites_survive_restart_and_reject_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut session = possu_clipboard::Session::default();
    session.observe(Some(Content::Text("你好".into())));
    session.observe(Content::image(1, 1, vec![10, 20, 30, 40]));
    let rows = session.observe(Some(Content::Files(vec!["文件".into(), "folder".into()])));
    save_favorites(d, rows).unwrap();
    let saved = read_favorites(d).unwrap();
    assert_eq!(saved.len(), 3);
    for (a, b) in saved.iter().zip(rows) {
        assert!(a.content == b.content);
    }
    save_favorites(d, &[]).unwrap();
    assert!(read_favorites(d).unwrap().is_empty());
    std::fs::write(d.join("Favorites.bin"), MAGIC).unwrap();
    assert!(read_favorites(d).is_err());
}
