#![cfg(windows)]
//! Cross-platform session history with optional background sampling.
#![forbid(unsafe_code)]
use std::{
    collections::HashSet,
    io,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_FILES: usize = 512;
pub const MAX_ITEMS: usize = 25;
pub const MAX_TEXT: usize = 1_048_576;

#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Image(Image),
    Files(Vec<PathBuf>),
}

impl Content {
    pub fn image(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if len == 0 || len > MAX_BYTES || data.len() != len {
            return None;
        }
        Some(Self::Image(Image {
            width,
            height,
            rgba: data.into(),
        }))
    }

    pub fn bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Image(image) => image.rgba.len(),
            Self::Files(paths) => paths.iter().map(|p| p.as_os_str().len()).sum(),
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Text(text) => !text.is_empty() && text.len() <= MAX_TEXT,
            Self::Image(img) => {
                img.width > 0
                    && img.height > 0
                    && img.rgba.len() <= MAX_BYTES
                    && (img.width as usize)
                        .checked_mul(img.height as usize)
                        .and_then(|v| v.checked_mul(4))
                        == Some(img.rgba.len())
            }
            Self::Files(paths) => {
                !paths.is_empty()
                    && paths.len() <= MAX_FILES
                    && paths.iter().all(|p| !p.as_os_str().is_empty())
                    && self.bytes() <= MAX_TEXT
            }
        }
    }
    fn matches(&self, query: &str) -> bool {
        match self {
            Self::Text(text) => text.to_lowercase().contains(query),
            Self::Image(i) => format!("剪贴板图片 image {}×{}", i.width, i.height).contains(query),
            Self::Files(paths) => paths
                .iter()
                .any(|p| p.to_string_lossy().to_lowercase().contains(query)),
        }
    }
}

#[derive(Clone)]
pub struct Item {
    pub id: String,
    pub content: Content,
    pub source: String,
    pub time: String,
}

pub fn matching(items: &[Item], pinned: &HashSet<String>, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut indices: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| query.is_empty() || item.content.matches(&query))
        .map(|(i, _)| i)
        .collect();
    indices.sort_by_key(|&i| !pinned.contains(&items[i].id));
    indices
}

pub struct System(arboard::Clipboard);
impl System {
    pub fn open() -> io::Result<Self> {
        arboard::Clipboard::new()
            .map(Self)
            .map_err(io::Error::other)
    }
    pub fn media(&mut self) -> Option<Content> {
        if let Ok(paths) = self.0.get().file_list()
            && !paths.is_empty()
        {
            return Some(Content::Files(paths));
        }
        let image = self.0.get_image().ok()?;
        Content::image(
            image.width.try_into().ok()?,
            image.height.try_into().ok()?,
            image.bytes.into_owned(),
        )
    }
    pub fn read(&mut self) -> io::Result<Option<Content>> {
        if let Some(content) = self.media() {
            return Ok(Some(content));
        }
        match self.0.get_text() {
            Ok(text) => Ok(Some(Content::Text(text))),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(e) => Err(io::Error::other(e)),
        }
    }
}

fn write(f: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> io::Result<()> {
    f(&mut System::open()?.0).map_err(io::Error::other)
}

/// Do not silently truncate a long clipboard into a valid color or text draft.
pub fn read_text(limit: usize) -> Option<String> {
    let text = System::open().ok()?.0.get_text().ok()?;
    within_limit(text, limit)
}
fn within_limit(text: String, limit: usize) -> Option<String> {
    (text.len() <= limit.saturating_mul(3) && text.encode_utf16().count() <= limit).then_some(text)
}
#[test]
fn bounded_unicode_clipboard() {
    assert_eq!(within_limit("图🍎".into(), 3).as_deref(), Some("图🍎"));
    assert_eq!(within_limit("图🍎".into(), 2), None);
    assert_eq!(within_limit("#FF00FFmore".into(), 7), None);
}

/// Large screen selections may be copied without retaining them in history.
pub fn copy_rgba(width: u32, height: u32, rgba: Vec<u8>) -> io::Result<()> {
    let (w, h) = (width as usize, height as usize);
    if rgba.is_empty() || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if rgba.len() <= MAX_BYTES {
        return copy_content(&Content::Image(Image {
            width,
            height,
            rgba: rgba.into(),
        }));
    }
    write(|cb| {
        cb.set_image(arboard::ImageData {
            width: w,
            height: h,
            bytes: rgba.into(),
        })
    })
}

pub fn copy(text: &str) -> io::Result<()> {
    write(|cb| cb.set_text(text))?;
    if text.len() <= MAX_TEXT {
        remember(Content::Text(text.to_owned()));
    }
    Ok(())
}
pub fn copy_content(content: &Content) -> io::Result<()> {
    if !content.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    match content {
        Content::Text(text) => return copy(text),
        Content::Files(paths) => write(|cb| cb.set().file_list(paths)),
        Content::Image(i) => write(|cb| {
            cb.set_image(arboard::ImageData {
                width: i.width as usize,
                height: i.height as usize,
                bytes: std::borrow::Cow::Borrowed(&i.rgba),
            })
        }),
    }?;
    remember(content.clone());
    Ok(())
}

static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(Default::default);
fn session() -> std::sync::MutexGuard<'static, Session> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

/// Record a successful copy, including copies made by native screen tools.
pub fn remember(content: Content) {
    session().observe(Some(content));
}

pub fn snapshot() -> Vec<Item> {
    session().items.clone()
}

pub fn restore(mut items: Vec<Item>) {
    items.retain(|item| item.content.valid());
    limit(&mut items);
    session().items = items;
}

/// Keep exactly one sampler. Re-check the generation before retaining a read
/// so a delayed clipboard owner cannot publish content after pause.
static MONITOR: Mutex<(bool, u64)> = Mutex::new((false, 0));
pub fn set_recording(enabled: bool) {
    let mut state = MONITOR.lock().unwrap();
    if state.0 == enabled {
        return;
    }
    state.0 = enabled;
    state.1 += 1;
    if !enabled {
        return;
    }
    let generation = state.1;
    std::thread::spawn(move || {
        loop {
            if MONITOR.lock().unwrap().1 != generation {
                break;
            }
            let current = System::open().and_then(|mut cb| cb.read());
            let large = matches!(current, Ok(Some(Content::Image(_))));
            if let Ok(Some(content)) = current {
                let guard = MONITOR.lock().unwrap();
                if guard.1 != generation {
                    break;
                }
                remember(content);
            }
            // Avoid repeatedly decoding a large screenshot at text sampling rates.
            std::thread::sleep(std::time::Duration::from_millis(if large {
                1500
            } else {
                500
            }));
        }
    });
}

pub fn history() -> io::Result<Vec<Item>> {
    refresh(System::open().and_then(|mut cb| cb.read()))
}
fn refresh(current: io::Result<Option<Content>>) -> io::Result<Vec<Item>> {
    let mut session = session();
    match current {
        Ok(content) => Ok(session.observe(content).to_vec()),
        Err(_) if !session.items.is_empty() => Ok(session.items.clone()),
        Err(e) => Err(e),
    }
}

#[derive(Default)]
pub struct Session {
    items: Vec<Item>,
    serial: u64,
}
impl Session {
    pub fn observe(&mut self, content: Option<Content>) -> &[Item] {
        if let Some(content) = content.filter(Content::valid) {
            if self.items.first().is_some_and(|i| i.content == content) {
                return &self.items;
            }
            let id = if let Some(i) = self.items.iter().position(|item| item.content == content) {
                self.items.remove(i).id
            } else {
                self.serial += 1;
                format!("session-{}-{}", std::process::id(), self.serial)
            };
            self.items.insert(
                0,
                Item {
                    id,
                    content,
                    source: "Possu".into(),
                    time: possu_core::time::clock(),
                },
            );
            limit(&mut self.items);
        }
        &self.items
    }
}

pub fn limit(items: &mut Vec<Item>) {
    items.truncate(MAX_ITEMS);
    let mut remaining = MAX_BYTES;
    items.retain(|item| {
        let size = item.content.bytes();
        if size > remaining {
            return false;
        }
        remaining -= size;
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_deduplicates_and_preserves_pins() {
        let mut session = Session::default();
        assert!(session.observe(None).is_empty());
        let first = Content::Text("First".into());
        let id = session.observe(Some(first.clone()))[0].id.clone();
        let rows = session.observe(Some(Content::Text("second".into())));
        let pins = HashSet::from([id.clone()]);
        assert_eq!(matching(rows, &pins, ""), [1, 0]);
        assert_eq!(matching(rows, &pins, " first "), [1]);
        let rows = session.observe(Some(first));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, id);
    }
    #[test]
    fn session_is_bounded_and_ignores_large_text() {
        let mut session = Session::default();
        for i in 0..30 {
            session.observe(Some(Content::Text(i.to_string())));
        }
        let rows = session.observe(Some(Content::Text("x".repeat(MAX_TEXT + 1))));
        assert_eq!(rows.len(), 25);
        assert!(matches!(&rows.last().unwrap().content,Content::Text(t) if t=="5"));
    }
    #[test]
    fn typed_history_preserves_pixels_paths_and_ids() {
        let mut session = Session::default();
        let img = Content::image(1, 1, vec![1, 2, 3, 4]).unwrap();
        let id = session.observe(Some(img.clone()))[0].id.clone();
        let files = Content::Files(vec!["work/文件夹".into(), "work/ReadMe.MD".into()]);
        session.observe(Some(files.clone()));
        session.observe(Some(Content::Text("work/文件夹".into())));
        let rows = session.observe(Some(img.clone()));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, id);
        assert!(rows[0].content == img && rows[2].content == files);
        assert_eq!(matching(rows, &HashSet::new(), "图片"), [0]);
        assert_eq!(matching(rows, &HashSet::new(), "readme.md"), [2]);
        assert!(Content::image(1, 2, vec![1; 4]).is_none());
        assert!(Content::image(u32::MAX, u32::MAX, vec![]).is_none());
        assert_eq!(session.observe(Some(Content::Files(vec![]))).len(), 3);
    }
}
