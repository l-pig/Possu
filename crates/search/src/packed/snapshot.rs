//! Immutable directory data is stored contiguously. A small, sorted path
//! index is needed only for home, USN updates and checkpointing. Updates
//! promote the affected directory to the mutable set in the catalog.
use super::{Records, Slice, storage::Storage};
use crate::{Catalog, Directory, DirectoryView, Links};
use std::{
    collections::{HashMap, hash_map::RandomState},
    hash::BuildHasher,
    path::{Path, PathBuf},
};

// Parent rows always precede children. Roots store a complete path, other
// rows only a component. The next offset delimits the packed file records.
const ROOT: u32 = u32::MAX;
const REMOVED: u32 = u32::MAX;
struct Row {
    offset: u32,
    parent: u32,
    name_len: u32,
    count: u32,
}
pub(crate) struct Snapshot {
    pub(crate) root: usize,
    data: Storage,
    blocks: Vec<Block>,
    stale_bytes: usize,
    rows: Vec<Row>,
    links: HashMap<u32, Box<Links>>,
    keys: Vec<(u32, u32)>,
    hash: RandomState,
}
// A false positive only costs a normal rank check. Every literal byte
// required by a fuzzy, wildcard or exact term must occur in its block.
#[derive(Default, Clone, Copy)]
struct Block {
    chars: u64,
    end: u32,
    extensions: u16,
    kinds: u8,
}
fn signature(text: &str) -> u64 {
    text.bytes().fold(0, |bits, b| {
        let n = match b {
            b'a'..=b'z' => b - b'a',
            b'0'..=b'9' => 26 + b - b'0',
            _ => 36 + b % 28,
        };
        bits | (1u64 << n)
    })
}
fn extension_bit(ext: &str) -> u16 {
    1 << (ext
        .bytes()
        .fold(0u8, |h, b| h.wrapping_mul(31).wrapping_add(b))
        % 16)
}
impl Snapshot {
    fn build_blocks(&mut self) {
        let mut blocks = Vec::new();
        let mut block = Block::default();
        let mut start = 0;
        let mut scratch = String::new();
        for (i, row) in self.rows.iter().enumerate() {
            if row.count != REMOVED {
                for r in self.view(i as u32).records.iter() {
                    let name = r.key.text(&mut scratch);
                    block.chars |= signature(name);
                    block.kinds |= 1 << r.kind.group();
                    if let Some((_, ext)) = name.rsplit_once('.') {
                        block.extensions |= extension_bit(ext);
                    }
                }
            }
            let end = self.end(i as u32);
            if end - start >= 512 || i + 1 == self.rows.len() {
                block.end = (i + 1) as u32;
                blocks.push(block);
                block = Block::default();
                start = end;
            }
        }
        blocks.shrink_to_fit();
        self.blocks = blocks;
    }

    pub(crate) fn scan(
        &mut self,
        q: &crate::Query,
        filter: crate::Filter,
        visit: &mut impl FnMut(DirectoryView<'_>),
    ) {
        // Parent components may satisfy a path query, so its name mask is empty.
        let needed = if q.path {
            0
        } else {
            q.terms
                .iter()
                .flat_map(|t| t.split('*'))
                .fold(0, |bits, t| bits | signature(t))
        };
        let extensions = q
            .extensions
            .iter()
            .fold(0, |bits, e| bits | extension_bit(e));
        let kinds = match filter {
            _ if q.near_suffix.is_some() => 1 << crate::Kind::App.group(),
            crate::Filter::Type(k) => 1 << k.group(),
            _ => u8::MAX,
        };
        let mut first = 0;
        #[cfg(windows)]
        let mut boundary = 0;
        for &block in &self.blocks {
            let rows = first..block.end;
            first = block.end;
            if block.chars & needed != needed
                || block.kinds & kinds == 0
                || (extensions != 0 && block.extensions & extensions == 0)
            {
                continue;
            }
            #[cfg(windows)]
            if let Storage::File(f) = &mut self.data {
                let start = self.rows[rows.start as usize].offset as usize;
                if start >= boundary {
                    boundary = f.advance(Some(start));
                }
            }
            for i in rows {
                if self.rows[i as usize].count != REMOVED {
                    visit(self.view(i));
                }
            }
        }
        #[cfg(windows)]
        if let Storage::File(f) = &mut self.data {
            f.advance(None);
        }
    }
}
impl Snapshot {
    pub(crate) fn new(root: usize, bytes: usize) -> Self {
        Self {
            root,
            blocks: Vec::new(),
            stale_bytes: 0,
            data: Storage::Heap(Vec::with_capacity(bytes.min(32 * 1024 * 1024))),
            rows: Vec::new(),
            links: HashMap::new(),
            keys: Vec::new(),
            hash: RandomState::new(),
        }
    }
    #[allow(unsafe_code)]
    fn name(&self, row: &Row) -> &Path {
        let start = row.offset as usize;
        // SAFETY: append copies one complete OsStr; reclaim moves it intact.
        Path::new(unsafe {
            std::ffi::OsStr::from_encoded_bytes_unchecked(
                &self.data[start..start + row.name_len as usize],
            )
        })
    }
    pub(crate) fn path(&self, mut i: u32) -> PathBuf {
        let mut parts = Vec::new();
        loop {
            let row = &self.rows[i as usize];
            parts.push(self.name(row));
            if row.parent == ROOT {
                break;
            }
            i = row.parent;
        }
        parts.into_iter().rev().collect()
    }
    fn matches(&self, mut i: u32, mut path: &Path) -> bool {
        loop {
            let row = &self.rows[i as usize];
            if row.parent == ROOT {
                return self.name(row) == path;
            }
            if path.file_name() != Some(self.name(row).as_os_str()) {
                return false;
            }
            let Some(parent) = path.parent() else {
                return false;
            };
            path = parent;
            i = row.parent;
        }
    }
    fn end(&self, i: u32) -> usize {
        self.rows
            .get(i as usize + 1)
            .map_or(self.data.len(), |r| r.offset as usize)
    }
    fn key(&self, path: &Path) -> u32 {
        self.hash.hash_one(path) as u32
    }
    pub(crate) fn append(&mut self, d: Directory, parent: Option<u32>) -> bool {
        let r = d.records;
        let name = match parent {
            Some(_) => {
                let Some(name) = r.path().file_name() else {
                    return false;
                };
                name
            }
            None => r.path().as_os_str(),
        }
        .as_encoded_bytes();
        let entries = &r.data[r.path_len as usize..];
        if name.is_empty()
            || r.count == REMOVED
            || self.data.len() + name.len() + entries.len() > u32::MAX as usize
        {
            return false;
        }
        let i = self.rows.len() as u32;
        if let Some(links) = d.links {
            self.links.insert(i, links);
        }
        self.keys.push((self.key(r.path()), i));
        self.rows.push(Row {
            offset: self.data.len() as u32,
            parent: parent.unwrap_or(ROOT),
            name_len: name.len() as u32,
            count: r.count,
        });
        self.data.edit().extend_from_slice(name);
        self.data.edit().extend_from_slice(entries);
        true
    }
    pub(crate) fn finish(&mut self) -> bool {
        self.data.edit().shrink_to_fit();
        self.rows.shrink_to_fit();
        self.keys.shrink_to_fit();
        self.keys.sort_unstable();
        // Duplicate paths indicate a malformed snapshot. Hash collisions are
        // legitimate and always resolved by comparing the original paths.
        let valid = self.keys.chunk_by(|a, b| a.0 == b.0).all(|group| {
            group.len() == 1 || {
                let mut seen = std::collections::HashSet::new();
                group.iter().all(|&(_, i)| seen.insert(self.path(i)))
            }
        });
        if valid {
            self.build_blocks();
        }
        #[cfg(windows)]
        if valid {
            let len = self.data.len();
            let ends = self
                .rows
                .iter()
                .skip(1)
                .map(|r| r.offset as usize)
                .chain([len]);
            self.data.seal(ends);
        }
        valid
    }
    fn view(&self, i: u32) -> DirectoryView<'_> {
        let row = &self.rows[i as usize];
        let start = row.offset as usize;
        // Row boundaries only come from complete in-process Records buffers.
        let records = Slice {
            data: &self.data[start..self.end(i)][row.name_len as usize..],
            count: row.count,
        };
        DirectoryView {
            path: crate::DirectoryPath::Packed(self, i),
            root: self.root,
            records,
            links: self.links.get(&i).map_or(&[], |v| &v.0),
        }
    }
    fn index(&self, path: &Path) -> Option<u32> {
        let key = self.key(path);
        let first = self.keys.partition_point(|&(k, _)| k < key);
        self.keys[first..]
            .iter()
            .take_while(|&&(k, _)| k == key)
            .map(|&(_, i)| i)
            .find(|&i| self.rows[i as usize].count != REMOVED && self.matches(i, path))
    }
    pub(crate) fn get(&self, path: &Path) -> Option<DirectoryView<'_>> {
        self.index(path).map(|i| self.view(i))
    }
    pub(crate) fn take(&mut self, path: &Path) -> Option<Directory> {
        let i = self.index(path)?;
        let r = self.view(i).records;
        let mut records = Records::new(path);
        records.data.extend_from_slice(r.data);
        records.count = r.count;
        self.stale_bytes += self.end(i) - self.rows[i as usize].offset as usize;
        self.rows[i as usize].count = REMOVED;
        Some(Directory {
            root: self.root,
            records,
            links: self.links.remove(&i),
        })
    }
    #[cfg(test)]
    pub(crate) fn iter(&self) -> impl Iterator<Item = DirectoryView<'_>> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.count != REMOVED)
            .map(|(i, _)| self.view(i as u32))
    }
}

impl Snapshot {
    // Rows follow buffer order, so moving a surviving range left never
    // overwrites a later source. Rebuild indices before serving lookups.
    fn reclaim(&mut self) {
        if self.stale_bytes == 0 {
            return;
        }
        // An updated parent may still anchor unchanged descendants. Keep
        // its name, dropping its records and excluding it from path lookups.
        let mut map = vec![ROOT; self.rows.len()];
        for (i, row) in self.rows.iter().enumerate().rev() {
            if (row.count != REMOVED || map[i] != ROOT) && row.parent != ROOT {
                map[row.parent as usize] = 0;
            }
        }
        let mut end = 0;
        let mut links = HashMap::new();
        let mut next = 0;
        for i in 0..self.rows.len() {
            let limit = self.end(i as u32);
            let row = &mut self.rows[i];
            if row.count == REMOVED && map[i] == ROOT {
                continue;
            }
            let start = row.offset as usize;
            let len = if row.count == REMOVED {
                row.name_len as usize
            } else {
                limit - start
            };
            self.data.edit().copy_within(start..start + len, end);
            row.offset = end as u32;
            end += len;
            if row.parent != ROOT {
                row.parent = map[row.parent as usize];
            }
            if let Some(link) = self.links.remove(&(i as u32)) {
                links.insert(next, link);
            }
            map[i] = next;
            next += 1;
        }
        self.keys.retain_mut(|(_, i)| {
            if self.rows[*i as usize].count == REMOVED {
                return false;
            }
            *i = map[*i as usize];
            true
        });
        let mut ids = map.into_iter();
        self.rows.retain(|_| ids.next().unwrap() != ROOT);
        self.links = links;
        self.data.edit().truncate(end);
        self.stale_bytes = 0;
    }
}

impl Catalog {
    // Scans release their windows as they advance. Also trim random reads
    // from home, updates and checkpoints across all volumes.
    #[cfg(windows)]
    pub fn trim_views(&mut self, volumes: &mut crate::ntfs::Volumes) {
        let mut warm = Vec::new();
        for data in self
            .dirs
            .snapshots
            .iter_mut()
            .map(|s| &mut s.data)
            .chain(volumes.storage())
        {
            if let Storage::File(f) = data {
                for w in &mut f.windows {
                    if w.used.get() != 0 {
                        warm.push((w, &f.handle));
                    }
                }
            }
        }
        warm.sort_unstable_by_key(|(w, _)| std::cmp::Reverse(w.used.get()));
        let mut budget = 1024 * 1024;
        for (w, handle) in warm {
            if w.len <= budget {
                budget -= w.len;
            } else {
                w.cool(handle);
            }
        }
    }

    #[cfg(all(windows, feature = "diagnostics"))]
    pub fn snapshot_path_bytes(&self) -> (usize, usize, usize) {
        let mut totals = (0, 0, 0);
        for s in &self.dirs.snapshots {
            for (i, row) in s.rows.iter().enumerate() {
                if row.count != REMOVED {
                    totals.0 += 1;
                    totals.1 += s.path(i as u32).as_os_str().len();
                }
                totals.2 += row.name_len as usize;
            }
        }
        totals
    }

    pub fn compact_index(&mut self) {
        let dirs = &mut self.dirs;
        let rows: usize = dirs.snapshots.iter().map(|s| s.rows.len()).sum();
        // Keep small edits cheap. Repack after substantial growth or churn.
        let pack = dirs.live.len() >= 1024.max(rows / 4);
        if !pack && dirs.live.capacity() > 4096.max(dirs.live.len() * 4) {
            dirs.live.shrink_to_fit();
        }
        let mut changed = std::collections::HashSet::new();
        for (i, s) in dirs.snapshots.iter_mut().enumerate() {
            if s.stale_bytes > 0 && (pack || s.stale_bytes >= s.data.len().div_ceil(4)) {
                s.reclaim();
                changed.insert(i);
            }
        }
        if pack {
            let mut by_root: HashMap<_, _> = dirs
                .snapshots
                .iter()
                .enumerate()
                .map(|(i, s)| (s.root, i))
                .collect();
            // Parent paths sort before descendants. A temporary hash index
            // lets new rows refer to both restored and newly added parents.
            let mut batch: Vec<_> = std::mem::take(&mut dirs.live).into_iter().collect();
            batch.sort_unstable_by(|a, b| {
                a.root
                    .cmp(&b.root)
                    .then_with(|| a.records.path().cmp(b.records.path()))
            });
            let mut parents = HashMap::new();
            let mut active = None;
            for dir in batch {
                let size = dir.records.data.len();
                if dir.records.path_len == 0 || size > u32::MAX as usize {
                    dirs.live.insert(dir);
                    continue;
                }
                let i = by_root.entry(dir.root).or_insert_with(|| {
                    dirs.snapshots.push(Snapshot::new(dir.root, 0));
                    dirs.snapshots.len() - 1
                });
                if dirs.snapshots[*i].data.len() + size > u32::MAX as usize {
                    *i = dirs.snapshots.len();
                    dirs.snapshots.push(Snapshot::new(dir.root, 0));
                }
                let s = &mut dirs.snapshots[*i];
                if active != Some(*i) {
                    parents.clear();
                    parents.extend(s.keys.iter().copied());
                    active = Some(*i);
                }
                let path = dir.records.path();
                let parent = path.parent().and_then(|p| {
                    let id = *parents.get(&s.key(p))?;
                    // Hash collisions fall back to a standalone path.
                    s.matches(id, p).then_some(id)
                });
                parents.insert(s.key(path), s.rows.len() as u32);
                assert!(s.append(dir, parent));
                changed.insert(*i);
            }
        }
        for i in changed {
            assert!(dirs.snapshots[i].finish(), "duplicate indexed directory");
        }
        dirs.snapshots.retain(|s| !s.rows.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Catalog, Entry, Filter, Kind};
    use std::collections::HashSet;
    #[test]
    fn compact_directory_storage_cost() {
        use std::mem::size_of;
        let mut c = Catalog::default();
        let parent = Path::new("root/projects/应用程序/workspace/packages/modules");
        c.dirs.live.insert(Directory::new(parent, 0));
        for i in 0..10_000 {
            let mut d = Directory::new(&parent.join(format!("{i:05}")), 0);
            d.records
                .push(crate::Record::new("readme.md".into(), Kind::File));
            d.records.compact();
            c.dirs.live.insert(d);
        }
        // Count allocated element capacity, excluding allocator and hash control bytes.
        let before = c.dirs.live.capacity() * size_of::<Directory>()
            + c.dirs
                .live
                .iter()
                .map(|d| d.records.data.capacity())
                .sum::<usize>();
        let flat = c
            .dirs
            .live
            .iter()
            .map(|d| d.records.data.len() + 24)
            .sum::<usize>();
        c.compact_index();
        let s = &c.dirs.snapshots[0];
        assert_eq!(size_of::<Row>(), 16);
        assert!(s.rows.iter().filter(|r| r.parent == 0).count() >= 9990);
        let after = s.data.len()
            + s.blocks.capacity() * size_of::<Block>()
            + s.rows.capacity() * size_of::<Row>()
            + s.keys.capacity() * size_of::<(u32, u32)>();
        eprintln!("10,000 children: live={before} flat={flat} packed={after} bytes");
        assert!(after < flat && flat < before);
        assert_eq!(
            c.dirs.iter().map(|d| d.records.len()).sum::<usize>(),
            10_000
        );
    }
    #[test]
    fn surviving_children_keep_removed_parent_names() {
        let mut s = Snapshot::new(0, 0);
        let root = Path::new("root");
        let parent = root.join("目录");
        let child = parent.join("child");
        assert!(s.append(Directory::new(Path::new("deleted"), 0), None));
        assert!(s.append(Directory::new(root, 0), None));
        assert!(s.append(Directory::new(&parent, 0), Some(1)));
        let mut d = Directory::new(&child, 0);
        d.records
            .push(crate::Record::new("report.txt".into(), Kind::File));
        assert!(s.append(d, Some(2)));
        assert!(s.finish());
        s.take(Path::new("deleted")).unwrap();
        s.take(&parent).unwrap();
        s.reclaim();
        assert!(s.finish());
        assert!(s.get(&parent).is_none());
        assert_eq!(s.path(s.index(&child).unwrap()), child);
        let mut c = Catalog::default();
        c.dirs.snapshots.push(s);
        for q in ["report", "目录/child/report", "ext:txt"] {
            let hits = c.find(q, Filter::All, &HashSet::new(), 0);
            assert_eq!(hits.entries[0].path, child.join("report.txt"));
        }
        let promoted = c.dirs.take(&child).unwrap();
        assert_eq!(promoted.records.path(), child);
        assert_eq!(promoted.records.iter().next().unwrap().file, "report.txt");
        c.compact_index();
        assert_eq!(c.dirs.snapshots[0].rows.len(), 1);
    }

    #[test]
    fn compact_after_directory_churn() {
        let mut c = Catalog::default();
        for i in 0..2048 {
            let path = std::path::PathBuf::from(format!("root/{i:04}"));
            let mut d = Directory::new(&path, i % 2);
            if i == 2047 {
                d.add_link((0, "target".into()));
            }
            c.dirs.live.insert(d);
        }
        c.compact_index();
        assert_eq!(c.dirs.live.capacity(), 0);
        assert_eq!(c.dirs.snapshots.len(), 2);
        let bytes = |c: &Catalog| c.dirs.snapshots.iter().map(|s| s.data.len()).sum::<usize>();
        let initial = bytes(&c);
        for i in 0..1024 {
            c.dirs.take(Path::new(&format!("root/{i:04}"))).unwrap();
        }
        c.compact_index();
        assert_eq!(bytes(&c), initial / 2);
        assert_eq!(c.dirs.iter().count(), 1024);
        assert_eq!(
            c.dirs.get(Path::new("root/2047")).unwrap().links[0].1,
            Path::new("target")
        );
        assert!(!c.dirs.contains(Path::new("root/0001")));
        for i in 1024..2048 {
            let d = c.dirs.take(Path::new(&format!("root/{i:04}"))).unwrap();
            c.dirs.live.insert(d);
        }
        c.compact_index();
        assert_eq!(bytes(&c), initial / 2);
        assert_eq!(c.dirs.iter().count(), 1024);
    }
    #[cfg(windows)]
    #[test]
    fn streaming_pages_survive_mapping_turnover() {
        let mut c = Catalog::default();
        let mut s = Snapshot::new(0, 0);
        let prefix = "x".repeat(112);
        let mut dir = Directory::new(Path::new("root"), 0);
        dir.records
            .push(crate::Record::new("match-first.txt".into(), Kind::File));
        assert!(s.append(dir, None));
        for i in 0..12000 {
            let path = PathBuf::from(format!("root/{i:05}"));
            let mut d = Directory::new(&path, 0);
            d.records.push(crate::Record::new(
                format!("{prefix}{i:05}.txt").into(),
                Kind::File,
            ));
            assert!(s.append(d, Some(0)));
        }
        assert!(s.finish());
        c.dirs.snapshots.push(s);
        for page in [0, 1, 0] {
            let result = c.find("*", Filter::All, &HashSet::new(), page);
            assert_eq!(result.counts[2], 12001);
            assert_eq!(result.entries.len(), 40);
            let expected = if page == 0 {
                PathBuf::from("root/match-first.txt")
            } else {
                PathBuf::from(format!("root/00039/{prefix}00039.txt"))
            };
            assert_eq!(result.entries[0].path, expected);
            let Storage::File(f) = &c.dirs.snapshots[0].data else {
                panic!("mapping missing")
            };
            assert!(f.windows.len() >= 3);
            assert!(f.windows.iter().all(|w| w.used.get() == 0));
        }
    }
    #[test]
    fn block_search_matches_live_pages_and_updates() {
        let mut c = Catalog::default();
        for i in 0..1200 {
            let path = PathBuf::from(format!("root/目录{i:04}"));
            let mut dir = Directory::new(&path, 0);
            for file in ["Report.md", "Ångström.rs", "文件.txt", "app.exe", "a-b.txt"] {
                dir.records.push(crate::Record::new(
                    file.into(),
                    if file.ends_with(".exe") {
                        Kind::App
                    } else {
                        Kind::File
                    },
                ));
            }
            c.dirs.live.insert(dir);
        }
        let pins = HashSet::from([PathBuf::from("root/目录0007/Report.md")]);
        let pages = |c: &mut Catalog| {
            [
                ("rt", Filter::All, 1),
                ("文件", Filter::Type(Kind::File), 2),
                ("ext:rs;txt", Filter::All, 1),
                ("*p*t.md", Filter::All, 0),
                ("文?.txt", Filter::All, 1),
                ("glob:Ångstr?m.*", Filter::All, 1),
                (r"re:^Report\.md$", Filter::Pinned, 0),
                (r"regex:目录0[123]\d{2}/文.", Filter::Type(Kind::File), 1),
                ("Ångström", Filter::All, 0),
                ("目录0214/", Filter::All, 0),
                ("*", Filter::Pinned, 0),
                ("app", Filter::Type(Kind::App), 1),
                ("not-found", Filter::All, 0),
            ]
            .map(|(q, f, p)| {
                let hits = c.find(q, f, &pins, p);
                (
                    hits.counts,
                    hits.entries.into_iter().map(|e| e.path).collect::<Vec<_>>(),
                )
            })
        };
        let expected = pages(&mut c);
        c.compact_index();
        assert_eq!(pages(&mut c), expected);
        let path = Path::new("root/目录0007");
        let mut changed = c.dirs.take(path).unwrap();
        changed
            .records
            .push(crate::Record::new("unique.zzz".into(), Kind::File));
        c.dirs.live.insert(changed);
        assert_eq!(
            c.find("ext:zzz", Filter::All, &pins, 0).entries[0].path,
            path.join("unique.zzz")
        );
        assert_eq!(pages(&mut c), expected);
    }

    #[test]
    fn snapshot_ranking_and_promotion() {
        let items = [
            ("C:/Apps/Editor.exe", Kind::App),
            ("C:/菜单/Editor.lnk", Kind::App),
            ("C:/文档/Editor.md", Kind::File),
            ("D:/Projects/Editor", Kind::Folder),
        ]
        .map(|(path, kind)| Entry::new(path.into(), kind));
        let mut c = Catalog::from_entries(&items);
        let mut menu = c.dirs.take(Path::new("C:/菜单")).unwrap();
        menu.add_link((0, items[0].path.clone()));
        c.dirs.live.insert(menu);
        let pinned = HashSet::from([items[2].path.clone()]);
        let results = |c: &mut Catalog| {
            ["editor", "ext:md", "*", "文档/Editor", "folder:editor"].map(|text| {
                let m = c.find(text, Filter::All, &pinned, 0);
                (
                    m.counts,
                    m.entries.into_iter().map(|e| e.path).collect::<Vec<_>>(),
                )
            })
        };
        let expected = results(&mut c);
        let mut snapshot = Snapshot::new(0, 0);
        for dir in c.dirs.live.drain() {
            assert!(snapshot.append(dir, None));
        }
        assert!(snapshot.finish());
        c.dirs.snapshots.push(snapshot);
        assert_eq!(results(&mut c), expected);
        let m = c.dirs.take(Path::new("C:/菜单")).unwrap();
        assert!(!c.dirs.contains(Path::new("C:/菜单")));
        assert_eq!(m.links.as_ref().unwrap().0[0].1, items[0].path);
        c.dirs.live.insert(m);
        assert_eq!(results(&mut c), expected);
        assert_eq!(c.dirs.iter().count(), 4);
    }
    #[test]
    fn duplicate_snapshot_path_is_invalid() {
        let mut s = Snapshot::new(0, 0);
        for _ in 0..2 {
            assert!(s.append(Directory::new(Path::new("same"), 0), None));
        }
        assert!(!s.finish());
    }
}
