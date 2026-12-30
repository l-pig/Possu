//! The worker builds and edits a Vec, then seals it into a private file.
//! Mapping is optional: low disk space or unavailable Windows APIs leave
//! the original bytes usable. Borrowed records never outlive a view.
use std::ops::{Index, Range};

pub(crate) enum Storage {
    Heap(Vec<u8>),
    #[cfg(feature = "native-index")]
    File(mapped::FileData),
}
impl Default for Storage {
    fn default() -> Self {
        Self::Heap(Vec::new())
    }
}
impl Storage {
    pub fn len(&self) -> usize {
        match self {
            Self::Heap(v) => v.len(),
            #[cfg(feature = "native-index")]
            Self::File(f) => f.len,
        }
    }
    pub fn edit(&mut self) -> &mut Vec<u8> {
        #[cfg(feature = "native-index")]
        if let Self::File(f) = self {
            *self = Self::Heap(f.copy());
        }
        match self {
            Self::Heap(v) => v,
            #[cfg(feature = "native-index")]
            Self::File(_) => unreachable!(),
        }
    }
    #[cfg(feature = "native-index")]
    pub fn seal(&mut self, ends: impl Iterator<Item = usize>) {
        if let Self::Heap(v) = self
            && (256 * 1024..=u32::MAX as usize).contains(&v.len())
            && let Ok(f) = mapped::FileData::new(v, ends)
        {
            *self = Self::File(f);
        }
    }
}
impl Index<Range<usize>> for Storage {
    type Output = [u8];
    fn index(&self, range: Range<usize>) -> &[u8] {
        if range.is_empty() {
            return &[];
        }
        match self {
            Self::Heap(v) => &v[range],
            #[cfg(feature = "native-index")]
            Self::File(f) => f.read(range),
        }
    }
}

#[cfg(feature = "native-index")]
pub(super) mod mapped {
    use possu_platform::mapping::{IndexFile, View};
    use std::{
        cell::{Cell, RefCell},
        collections::HashSet,
        io,
        ops::Range,
        sync::atomic::{AtomicU64, Ordering},
    };
    // A record may cross a boundary. Extend only the window containing its
    // start, keeping all offsets aligned to Windows allocation granularity.
    const BLOCK: usize = 512 * 1024;

    static CLOCK: AtomicU64 = AtomicU64::new(1);
    pub(crate) struct Window {
        address: View,
        offset: usize,
        pub(crate) len: usize,
        pub(crate) used: Cell<u64>,
    }
    impl Window {
        fn map(handle: &IndexFile, offset: usize, len: usize) -> io::Result<Self> {
            let address = handle.view(offset, len)?;
            Ok(Self {
                address,
                offset,
                len,
                used: Cell::new(0),
            })
        }
        fn bytes(&self) -> &[u8] {
            &self.address
        }
        pub(crate) fn cool(&mut self, handle: &IndexFile) {
            // Map first: allocation failure must never lose the index.
            if let Ok(next) = Self::map(handle, self.offset, self.len) {
                *self = next;
            }
        }
    }
    pub(crate) struct FileData {
        pub(crate) windows: Vec<Window>,
        pub(crate) handle: IndexFile,
        pub(super) len: usize,
        last: Cell<Option<usize>>,
        touched: RefCell<HashSet<usize>>,
    }
    impl FileData {
        pub(super) fn new(bytes: &[u8], ends: impl Iterator<Item = usize>) -> io::Result<Self> {
            let base = crate::ntfs::location().ok_or(io::ErrorKind::NotFound)?;
            let handle = IndexFile::create(&base, bytes)?;
            let len = bytes.len();
            let mut sizes: Vec<_> = (0..len)
                .step_by(BLOCK)
                .map(|start| BLOCK.min(len - start))
                .collect();
            let mut start = 0;
            for end in ends {
                if end <= start || end > len {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let i = start / BLOCK;
                sizes[i] = sizes[i].max(end - i * BLOCK);
                start = end;
            }
            if start != len {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let windows = sizes
                .into_iter()
                .enumerate()
                .map(|(i, n)| Window::map(&handle, i * BLOCK, n))
                .collect::<io::Result<_>>()?;
            Ok(Self {
                windows,
                handle,
                len,
                last: Cell::new(None),
                touched: RefCell::default(),
            })
        }
        pub(super) fn read(&self, range: Range<usize>) -> &[u8] {
            let i = range.start / BLOCK;
            let w = &self.windows[i];
            if self.last.replace(Some(i)) != Some(i) || w.used.get() == 0 {
                if w.used.get() == 0 {
                    self.touched.borrow_mut().insert(i);
                }
                w.used.set(CLOCK.fetch_add(1, Ordering::Relaxed));
            }
            &w.bytes()[range.start - w.offset..range.end - w.offset]
        }
        // Visits also touch parent names in older windows. Only revisit
        // those windows, avoiding a quadratic scan of a large volume.
        pub(crate) fn advance(&mut self, offset: Option<usize>) -> usize {
            let keep = offset.map(|n| n / BLOCK);
            self.touched.get_mut().retain(|&i| {
                let w = &mut self.windows[i];
                if Some(i) != keep && w.used.get() != 0 {
                    w.cool(&self.handle);
                }
                w.used.get() != 0
            });
            keep.map_or(0, |i| (i + 1) * BLOCK)
        }
        pub(super) fn copy(&self) -> Vec<u8> {
            let mut v = Vec::with_capacity(self.len);
            for w in &self.windows {
                v.extend_from_slice(&w.bytes()[..w.len.min(BLOCK)]);
            }
            v
        }
    }
}

#[cfg(all(test, feature = "native-index"))]
#[test]
fn mapped_ranges_survive_eviction_and_edit() {
    const M: usize = 1024 * 1024;
    let bytes: Vec<_> = (0..3 * M + 123).map(|i| (i % 251) as u8).collect();
    let mut data = Storage::Heap(bytes.clone());
    let ends = [M - 13, M + 20, 3 * M + 12, bytes.len()];
    data.seal(ends.into_iter());
    for _ in 0..2 {
        let mut start = 0;
        for end in ends {
            assert_eq!(&data[start..end], &bytes[start..end]);
            start = end;
        }
        let Storage::File(f) = &mut data else {
            panic!("expected a file mapping")
        };
        for w in &mut f.windows {
            w.cool(&f.handle);
            assert_eq!(w.used.get(), 0);
        }
    }
    assert_eq!(data.edit(), &bytes);
    data.edit().push(99);
    assert_eq!(data.len(), bytes.len() + 1);
}
