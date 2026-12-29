//! Mutable directories prefix their records with a path. Snapshots store a
//! component instead. ASCII case changes share the original name bytes.
use super::{Kind, Record};
use std::{ffi::OsStr, path::Path};

pub(super) type View<'a> = Record<&'a OsStr, Key<'a>>;

#[derive(Clone, Copy, Debug)]
pub(super) struct Key<'a> {
    raw: &'a str,
    fold: bool,
}
impl Key<'_> {
    pub fn text<'a>(&'a self, scratch: &'a mut String) -> &'a str {
        if !self.fold {
            return self.raw;
        }
        scratch.clear();
        scratch.push_str(self.raw);
        scratch.make_ascii_lowercase();
        scratch
    }
}
#[derive(Default)]
pub(super) struct Records {
    data: Vec<u8>,
    count: u32,
    path_len: u32,
}
const HIDDEN: u8 = 4;
const METADATA: u8 = 8;
const DESCEND: u8 = 16;
const TRAVERSAL_ONLY: u8 = 32;
const FOLD_ASCII: u8 = 64;
const WIDE: u8 = 128;
impl Records {
    pub fn new(path: &Path) -> Self {
        let data = path.as_os_str().as_encoded_bytes().to_vec();
        Self {
            path_len: data.len().try_into().expect("directory path too long"),
            data,
            count: 0,
        }
    }
    pub fn view(&self) -> Slice<'_> {
        Slice {
            data: &self.data[self.path_len as usize..],
            #[cfg(any(windows, test))]
            count: self.count,
        }
    }
    #[allow(unsafe_code)]
    pub fn path(&self) -> &Path {
        // SAFETY: new copies the complete encoded path. push only appends
        // records after this immutable prefix, including after reallocations.
        Path::new(unsafe {
            OsStr::from_encoded_bytes_unchecked(&self.data[..self.path_len as usize])
        })
    }
    #[cfg(test)]
    pub fn iter(&self) -> impl Iterator<Item = View<'_>> {
        self.view().iter()
    }
    pub fn children(&self) -> impl Iterator<Item = &OsStr> {
        self.view().children()
    }

    pub fn len(&self) -> usize {
        self.count as usize
    }
    pub fn compact(&mut self) {
        self.data.shrink_to_fit();
    }
    pub fn push(&mut self, r: Record) {
        let file = r.file.as_encoded_bytes();
        let shared = file.eq_ignore_ascii_case(r.key.as_bytes());
        let lower = if shared { &[][..] } else { r.key.as_bytes() };
        // Windows directory entries contain at most 255 UTF-16 code units.
        let file_len = u16::try_from(file.len()).expect("file name too long");
        let key_len = u16::try_from(lower.len()).expect("search key too long");
        let mut flags = match r.kind {
            Kind::App => 0,
            Kind::File => 1,
            Kind::Folder => 2,
        };
        if r.descend {
            flags |= DESCEND;
        }
        if r.traversal_only {
            flags |= TRAVERSAL_ONLY;
        }
        if r.hidden {
            flags |= HIDDEN;
        }
        if r.modified != 0 {
            flags |= METADATA;
        }
        if shared && file != r.key.as_bytes() {
            flags |= FOLD_ASCII;
        }
        if file_len <= 255 && key_len == 0 {
            self.data.extend([flags, file_len as u8]);
        } else {
            self.data.push(flags | WIDE);
            self.data.extend(file_len.to_le_bytes());
            self.data.extend(key_len.to_le_bytes());
        }
        self.data.extend_from_slice(file);
        self.data.extend_from_slice(lower);
        if flags & METADATA != 0 {
            self.data.extend(r.modified.to_le_bytes());
            #[cfg(windows)]
            self.data.extend(r.bytes.to_le_bytes());
        }
        self.count += u32::from(!r.traversal_only);
    }
}
#[derive(Clone, Copy)]
pub(super) struct Slice<'a> {
    data: &'a [u8],
    #[cfg(any(windows, test))]
    count: u32,
}
impl<'a> Slice<'a> {
    #[cfg(any(windows, test))]
    pub fn len(self) -> usize {
        self.count as usize
    }
    pub fn iter(self) -> impl Iterator<Item = View<'a>> {
        self.all().filter(|r| !r.traversal_only)
    }
    pub fn children(self) -> impl Iterator<Item = &'a OsStr> {
        self.all().filter(|r| r.descend).map(|r| r.file)
    }
    #[allow(unsafe_code)]
    fn all(self) -> impl Iterator<Item = View<'a>> {
        let mut src = self.data;
        std::iter::from_fn(move || {
            let flags = *src.first()?;
            let (len, key_len, header) = if flags & WIDE == 0 {
                let n = src[1] as usize;
                (n, 0, 2)
            } else {
                (
                    u16::from_le_bytes([src[1], src[2]]) as usize,
                    u16::from_le_bytes([src[3], src[4]]) as usize,
                    5,
                )
            };
            let (file, tail) = src[header..].split_at(len);
            let (lower, rest) = tail.split_at(key_len);
            src = rest;
            let mut number = || {
                if flags & METADATA == 0 {
                    return 0;
                }
                let (value, rest) = src.split_at(8);
                src = rest;
                u64::from_le_bytes(value.try_into().unwrap())
            };
            // SAFETY: push copies an entire OsStr from this process and its
            // UTF-8 key, with exact byte lengths. A shared key is used only
            // when only ASCII case differs from a valid str. Storage is
            // immutable while borrowed, including mapped snapshots.
            let (file, key) = unsafe {
                (
                    OsStr::from_encoded_bytes_unchecked(file),
                    std::str::from_utf8_unchecked(if lower.is_empty() { file } else { lower }),
                )
            };
            Some(Record {
                file,
                key: Key {
                    raw: key,
                    fold: flags & FOLD_ASCII != 0,
                },
                kind: match flags & 3 {
                    0 => Kind::App,
                    1 => Kind::File,
                    _ => Kind::Folder,
                },
                hidden: flags & HIDDEN != 0,
                descend: flags & DESCEND != 0,
                traversal_only: flags & TRAVERSAL_ONLY != 0,
                modified: number(),
                #[cfg(windows)]
                bytes: number(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ascii_case_shares_bytes_and_preserves_order() {
        let mut records = Records::default();
        for name in ["文档.AbC", "文档.abc", "文档.Abd"] {
            records.push(Record::new(name.into(), Kind::File));
        }
        assert_eq!(records.data.len(), 3 * (2 + "文档.AbC".len()));
        let keys: Vec<_> = records.iter().map(|r| r.key).collect();
        let names: Vec<_> = keys
            .iter()
            .map(|k| k.text(&mut String::new()).to_owned())
            .collect();
        assert_eq!(names[0], names[1]);
        assert!(names[1] < names[2]);
        assert_eq!(keys[0].text(&mut String::new()), "文档.abc");
    }
    #[test]
    fn directory_prefix_and_length_boundaries() {
        let path = Path::new("目录/sub");
        let mut records = Records::new(path);
        let names = [
            "A".repeat(255),
            "界".repeat(86),
            "İ".repeat(10),
            "a".repeat(255),
        ];
        for name in &names {
            records.push(Record::new(name.into(), Kind::File));
        }
        records.compact();
        assert_eq!(records.path(), path);
        assert_eq!(records.iter().count(), names.len());
        for (view, name) in records.iter().zip(names) {
            assert_eq!(view.file, OsStr::new(&name));
            assert_eq!(view.key.text(&mut String::new()), name.to_lowercase());
        }
    }
    #[test]
    fn packed_names_and_metadata() {
        let mut records = Records::default();
        let names = ["lowercase.txt", "大写İ.TXT", "📦.exe", "重复", "Résumé.TXT"];
        for (i, name) in names.iter().enumerate() {
            let mut r = Record::new(name.into(), Kind::File);
            r.hidden = i % 2 == 0;
            r.modified = i as u64;
            #[cfg(windows)]
            {
                r.bytes = i as u64 * 100;
            }
            records.push(r);
        }
        records.compact();
        for (i, r) in records.iter().enumerate() {
            assert_eq!(r.file, names[i]);
            assert_eq!(r.key.text(&mut String::new()), names[i].to_lowercase());
            assert_eq!(r.hidden, i % 2 == 0);
            assert_eq!(r.modified, i as u64);
            #[cfg(windows)]
            assert_eq!(r.bytes, i as u64 * 100);
        }
        assert_eq!(records.iter().count(), names.len());
    }
    #[cfg(windows)]
    #[test]
    fn non_unicode_name() {
        use std::os::windows::ffi::OsStringExt;
        let file = std::ffi::OsString::from_wide(&[0xd800, 65, 0xffff]);
        let mut r = Records::default();
        r.push(Record::new(file.clone(), Kind::File));
        let v = r.iter().next().unwrap();
        assert_eq!(v.file, file);
        assert_eq!(
            v.key.text(&mut String::new()),
            file.to_string_lossy().to_lowercase()
        );
    }
}

#[cfg(any(windows, test))]
mod snapshot;
#[cfg(any(windows, test))]
pub(super) mod storage;
#[cfg(any(windows, test))]
pub(super) use snapshot::Snapshot;
