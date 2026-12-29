//! Read-only NTFS bootstrap and journal tail. Each volume owns an independent
//! cursor, so a failed volume can switch to directory traversal in isolation.
mod cache;
use super::*;
pub use cache::location;
use packed::storage::Storage;
use possu_platform::ntfs::*;
use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
};
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

struct Node {
    id: u64,
    name: OsString,
    attrs: u32,
}
impl Node {
    fn directory(&self) -> bool {
        self.attrs & FILE_ATTRIBUTE_DIRECTORY != 0
    }
    fn reparse(&self) -> bool {
        self.attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
}
fn decode(data: &[u8], visit: impl FnMut(u64, Node, u32)) -> io::Result<u64> {
    decode_records(data, false, visit)
}
fn decode_records(
    mut data: &[u8],
    redacted: bool,
    mut visit: impl FnMut(u64, Node, u32),
) -> io::Result<u64> {
    if data.len() < 8 {
        return Err(invalid());
    }
    let cursor = u64::from_le_bytes(data[..8].try_into().unwrap());
    data = &data[8..];
    while !data.is_empty() {
        if data.len() < 60 {
            return Err(invalid());
        }
        let word = |i: usize| u16::from_le_bytes(data[i..i + 2].try_into().unwrap());
        let dword = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        let id = |i: usize| u64::from_le_bytes(data[i..i + 8].try_into().unwrap());
        let size = dword(0) as usize;
        let start = word(58) as usize;
        let len = word(56) as usize;
        if word(4) != 2
            || start < 60
            || (len == 0 && !redacted)
            || len > 510
            || !len.is_multiple_of(2)
            || start + len > size
            || size > data.len()
        {
            return Err(invalid());
        }
        let mut name = [0u16; 255];
        for (i, ch) in name[..len / 2].iter_mut().enumerate() {
            *ch = word(start + i * 2);
        }
        let name = &name[..len / 2];
        if name.iter().any(|&u| matches!(u, 0 | 47 | 58 | 92)) || name == [46, 46] {
            return Err(invalid());
        }
        if name != [46] {
            visit(
                id(16),
                Node {
                    id: id(8),
                    attrs: dword(52),
                    name: OsString::from_wide(name),
                },
                dword(40),
            );
        }
        data = &data[size..];
    }
    Ok(cursor)
}

// The lower 48 bits identify the MFT entry. Preserve the sequence number
// everywhere else so reuse of a deleted record cannot alias its previous path.
fn root_id(id: u64) -> bool {
    id & 0xffff_ffff_ffff == 5
}
// The bulk MFT snapshot is read mostly. Store names consecutively and
// search sorted IDs without allocating a hash bucket and string per folder.
struct Branch {
    id: u64,
    parent: u64,
    start: u32,
    len: u32,
}
#[derive(Default)]
struct Tree {
    branches: Vec<Branch>,
    names: Storage,
    table: Storage,
    removed: HashSet<u64>,
    changes: HashMap<u64, (u64, Box<OsStr>)>,
}
impl Tree {
    fn append(&mut self, id: u64, parent: u64, name: &OsStr) -> io::Result<()> {
        let bytes = name.as_encoded_bytes();
        if bytes.is_empty() || bytes.len() > (u32::MAX as usize).saturating_sub(self.names.len()) {
            return Err(invalid());
        }
        self.branches.push(Branch {
            id,
            parent,
            start: self.names.len() as u32,
            len: bytes.len() as u32,
        });
        self.names.edit().extend_from_slice(bytes);
        Ok(())
    }
    fn finish(&mut self) -> io::Result<()> {
        // Name ranges follow append order, before the ID sort.
        self.names.edit().shrink_to_fit();
        self.names.seal(
            self.branches
                .iter()
                .map(|b| b.start as usize + b.len as usize),
        );
        self.branches.sort_unstable_by_key(|b| b.id);
        if self
            .branches
            .windows(2)
            .any(|pair| pair[0].id == pair[1].id)
        {
            return Err(invalid());
        }
        // Explicit encoding avoids exposing padding and unaligned typed loads.
        let rows = self.branches.len();
        let table = self.table.edit();
        table.reserve_exact(rows * Self::WIDTH);
        for b in std::mem::take(&mut self.branches) {
            table.extend(b.id.to_le_bytes());
            table.extend(b.parent.to_le_bytes());
            table.extend(b.start.to_le_bytes());
            table.extend(b.len.to_le_bytes());
        }
        self.table.seal((1..=rows).map(|i| i * Self::WIDTH));
        Ok(())
    }
    const WIDTH: usize = 24;
    fn branch(&self, i: usize) -> Branch {
        let start = i * Self::WIDTH;
        let bytes = &self.table[start..start + Self::WIDTH];
        Branch {
            id: u64::from_le_bytes(bytes[..8].try_into().unwrap()),
            parent: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            start: u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
            len: u32::from_le_bytes(bytes[20..].try_into().unwrap()),
        }
    }
    fn original(&self, id: u64) -> Option<Branch> {
        let (mut left, mut right) = (0, self.table.len() / Self::WIDTH);
        while left < right {
            let mid = left + (right - left) / 2;
            let b = self.branch(mid);
            match b.id.cmp(&id) {
                std::cmp::Ordering::Less => left = mid + 1,
                std::cmp::Ordering::Greater => right = mid,
                std::cmp::Ordering::Equal => return Some(b),
            }
        }
        None
    }
    #[allow(unsafe_code)]
    fn name(&self, branch: &Branch) -> &OsStr {
        let start = branch.start as usize;
        // SAFETY: append stores the full OsStr bytes and exact bounds.
        // Sorting moves offsets together, and deleted rows are skipped.
        unsafe {
            OsStr::from_encoded_bytes_unchecked(&self.names[start..start + branch.len as usize])
        }
    }
    fn iter(&self) -> impl Iterator<Item = (u64, u64, &OsStr)> {
        (0..self.table.len() / Self::WIDTH)
            .map(|i| self.branch(i))
            .filter(|b| !self.removed.contains(&b.id))
            .map(|b| (b.id, b.parent, self.name(&b)))
            .chain(
                self.changes
                    .iter()
                    .map(|(&id, (parent, name))| (id, *parent, name.as_ref())),
            )
    }
    fn lookup(&self, id: u64) -> Option<(u64, &OsStr)> {
        if let Some((parent, name)) = self.changes.get(&id) {
            return Some((*parent, name));
        }
        if self.removed.contains(&id) {
            return None;
        }
        let b = self.original(id)?;
        Some((b.parent, self.name(&b)))
    }
    fn path(&self, root: &Path, mut id: u64) -> Option<PathBuf> {
        let mut parts = Vec::new();
        while !root_id(id) {
            if parts.len() > 1024 {
                return None;
            }
            let (parent, name) = self.lookup(id)?;
            parts.push(name);
            id = parent;
        }
        let mut path = root.to_owned();
        path.extend(parts.into_iter().rev());
        Some(path)
    }
    fn event(&mut self, parent: u64, node: Node, reason: u32) {
        if !node.directory() {
            return;
        }
        let deleted = reason & USN_REASON_FILE_DELETE != 0;
        if !deleted
            && (reason & USN_REASON_RENAME_OLD_NAME != 0
                || self.lookup(node.id) == Some((parent, node.name.as_os_str())))
        {
            return;
        }
        // Tombstones cover only IDs present in the immutable base.
        if self.original(node.id).is_some() {
            self.removed.insert(node.id);
        }
        if deleted {
            self.changes.remove(&node.id);
        } else {
            self.changes
                .insert(node.id, (parent, node.name.into_boxed_os_str()));
        }
    }
}
#[derive(Default)]
struct Build {
    cursor: u64,
    children: HashMap<u64, Vec<Node>>,
    queue: VecDeque<(u64, PathBuf)>,
}
pub(crate) struct Volume {
    file: VolumeFile,
    unprivileged: bool,
    serial: u32,
    cache: cache::State,
    root: usize,
    path: PathBuf,
    journal_id: u64,
    next: i64,
    buf: Vec<u8>,
    tree: Tree,
    build: Option<Build>,
}
impl Volume {
    fn open(root: usize, path: &Path) -> io::Result<Self> {
        let (file, unprivileged, serial) = open_volume(path)?;
        let log = journal(&file)?;
        if unprivileged {
            // Probe before committing to a scan. Older Windows/filesystems may
            // support QUERY but not the unprivileged reader.
            changes(&file, true, log.next, log.id, &mut [0; 4096])?;
        }
        Ok(Self {
            file,
            unprivileged,
            serial,
            cache: Default::default(),
            root,
            path: path.to_owned(),
            journal_id: log.id,
            next: log.next,
            buf: Vec::new(),
            tree: Tree::default(),
            build: Some(Build::default()),
        })
    }
    // One bounded IO batch or one directory per step. Capture NextUsn before
    // enumeration, then replay changes even if a file changed during the walk.
    fn step(&mut self, c: &mut Catalog) -> io::Result<()> {
        let Some(b) = self.build.as_mut() else {
            return Ok(());
        };
        if self.unprivileged {
            // No MFT enumeration permission. Build the same parent-ID tree
            // during the first accessible directory walk, then checkpoint it.
            let (parent, dir) = b.queue.pop_front().unwrap_or((5, self.path.clone()));
            let id = if dir == self.path {
                Some(5)
            } else {
                directory_id(&dir).ok()
            };
            if let Some(id) = id {
                if dir != self.path {
                    self.tree
                        .append(id, parent, dir.file_name().ok_or_else(invalid)?)?;
                }
                let pending = std::mem::take(&mut c.pending);
                c.read(dir, self.root);
                b.queue.extend(
                    std::mem::replace(&mut c.pending, pending)
                        .into_iter()
                        .map(|(path, _)| (id, path)),
                );
            }
            if b.queue.is_empty() {
                self.tree.finish()?;
                self.build = None;
            }
            return Ok(());
        }
        if let Some((parent, dir)) = b.queue.pop_front() {
            let entries = b.children.remove(&parent).unwrap_or_default();
            c.import(self.root, dir, entries, &mut b.queue);
            if b.queue.is_empty() {
                self.build = None;
            }
            return Ok(());
        }
        self.buf.resize(1024 * 1024, 0);
        let n = match enumerate(&self.file, b.cursor, &mut self.buf)? {
            Some(n) => n,
            None => {
                if !b.children.contains_key(&5) {
                    return Err(invalid());
                }
                self.buf = Vec::new();
                self.tree.finish()?;
                b.queue.push_back((5, self.path.clone()));
                return Ok(());
            }
        };
        let mut tree_result = Ok(());
        let next = decode(&self.buf[..n], |parent, node, _| {
            if root_id(node.id) {
                return;
            }
            if node.directory() && tree_result.is_ok() {
                tree_result = self.tree.append(node.id, parent, &node.name);
            }
            b.children
                .entry(if root_id(parent) { 5 } else { parent })
                .or_default()
                .push(node);
        })?;
        tree_result?;
        if next <= b.cursor {
            return Err(invalid());
        }
        b.cursor = next;
        Ok(())
    }
    fn poll(&mut self, c: &mut Catalog) -> io::Result<bool> {
        let log = journal(&self.file)?;
        if log.id != self.journal_id
            || self.next < log.first.max(log.lowest)
            || self.next > log.next
        {
            return Err(invalid());
        }
        if self.next == log.next {
            return Ok(false);
        }
        // Grow for journal bursts, then return to a small steady-state buffer.
        let size = if log.next - self.next > 128 * 1024 {
            1024 * 1024
        } else {
            128 * 1024
        };
        self.buf.resize(size, 0);
        let n = changes(
            &self.file,
            self.unprivileged,
            self.next,
            self.journal_id,
            &mut self.buf,
        )?;
        let mut parents = HashSet::new();
        let next = decode_records(&self.buf[..n], self.unprivileged, |parent, node, reason| {
            parents.insert(parent);
            // Redacted records identify the changed parent but have no name.
            // Newly discovered children get their real IDs during traversal.
            if node.name.is_empty() {
                if reason & (USN_REASON_FILE_DELETE | USN_REASON_RENAME_OLD_NAME) != 0 {
                    self.tree.event(parent, node, USN_REASON_FILE_DELETE);
                }
            } else {
                self.tree.event(parent, node, reason);
            }
        })? as i64;
        if next <= self.next {
            return Err(invalid());
        }
        self.next = next;
        if self.buf.len() > 128 * 1024 {
            self.buf = Vec::new();
        }
        // Read each affected parent once to reconcile deletes, both sides of
        // renames, and multiple writes to the same file.
        let paths: Vec<_> = parents
            .into_iter()
            .filter_map(|id| self.tree.path(&self.path, id))
            .collect();
        Ok(c.refresh_parents(paths.iter().map(PathBuf::as_path)))
    }
}

impl Catalog {
    fn import(
        &mut self,
        root: usize,
        dir: PathBuf,
        nodes: Vec<Node>,
        queue: &mut VecDeque<(u64, PathBuf)>,
    ) {
        let mut folder = Directory::new(&dir, root);
        if let Some(home) = &mut self.home
            && dir.parent().and_then(|p| home.get(p)) == Some(&true)
        {
            home.insert(dir.clone(), true);
        }
        let home = self.home.as_ref().is_some_and(|h| h.contains_key(&dir));
        for node in nodes {
            let name = &node.name;
            if name.eq_ignore_ascii_case("desktop.ini")
                || (dir.parent().is_none()
                    && (name.eq_ignore_ascii_case("$Recycle.Bin")
                        || name.eq_ignore_ascii_case("System Volume Information")
                        || node.id & 0xffff_ffff_ffff < 16))
            {
                continue;
            }
            let folder_item = node.directory();
            let redirect = node.reparse();
            if !self.rules.is_empty() && excluded(&dir.join(name), folder_item, &self.rules) {
                continue;
            }
            if folder_item && !redirect {
                let path = dir.join(name);
                let priority = self.priority.contains(&path) || home;

                if priority {
                    queue.push_front((node.id, path));
                } else {
                    queue.push_back((node.id, path));
                }
            }
            let kind = classify(name, folder_item);
            let mut record = Record::new(node.name, kind);
            record.hidden = node.attrs & 6 != 0;
            record.descend = folder_item && !redirect;
            // USN records don't contain file sizes or last-write timestamps.
            // Fetch them for home ranking and visible search hits only.
            if home && let Ok(meta) = fs::symlink_metadata(dir.join(&record.file)) {
                record.modified = meta.last_write_time();
                record.bytes = meta.len();
            }
            if kind == Kind::App
                && !redirect
                && record.key.ends_with(".lnk")
                && let Some(path) = possu_files::links::target(&dir.join(&record.file))
            {
                folder.add_link((folder.records.len(), path));
            }
            folder.records.push(record);
        }
        folder.records.compact();
        self.counts[root] += folder.records.len();
        self.dirs.live.replace(folder);
    }
}

#[derive(Default)]
pub struct Volumes(Vec<Volume>);
impl Volumes {
    pub fn start(c: &mut Catalog) -> Self {
        let mut all = Vec::new();
        c.pending.retain(|(p, i)| {
            if !c.roots[*i].1
                && let Ok(volume) = Volume::open(*i, p)
            {
                all.push(volume);
                false
            } else {
                true
            }
        });
        Self(all)
    }
    pub fn roots(&self) -> HashSet<PathBuf> {
        self.0.iter().map(|v| v.path.clone()).collect()
    }
    pub(crate) fn storage(&mut self) -> impl Iterator<Item = &mut Storage> {
        self.0
            .iter_mut()
            .flat_map(|v| [&mut v.tree.names, &mut v.tree.table])
    }
    pub fn active(&self) -> bool {
        !self.0.is_empty()
    }
    pub fn building(&self) -> bool {
        self.0.iter().any(|v| v.build.is_some())
    }
    pub fn step(&mut self, c: &mut Catalog) {
        if let Some(i) = self.0.iter().position(|v| v.build.is_some())
            && self.0[i].step(c).is_err()
        {
            self.fallback(i, c);
        }
    }
    pub fn scan_step(&mut self, c: &mut Catalog) {
        let pending = c.pending.front().cloned();
        c.step();
        if let Some((path, root)) = pending
            && let Some(v) = self.0.iter_mut().find(|v| v.root == root && v.unprivileged)
            && c.dirs.contains(&path)
            && let Some(parent) = path.parent()
            && let Some(name) = path.file_name()
            && let Ok(id) = directory_id(&path)
            && let Ok(parent) = directory_id(parent)
        {
            v.tree.event(
                parent,
                Node {
                    id,
                    name: name.to_owned(),
                    attrs: FILE_ATTRIBUTE_DIRECTORY,
                },
                0,
            );
        }
    }
    pub fn unprivileged(&self) -> HashSet<PathBuf> {
        self.0
            .iter()
            .filter(|v| v.unprivileged)
            .map(|v| v.path.clone())
            .collect()
    }
    pub fn poll(&mut self, c: &mut Catalog) -> bool {
        let mut dirty = false;
        for i in (0..self.0.len()).rev() {
            if self.0[i].build.is_none() {
                match self.0[i].poll(c) {
                    Ok(changed) => dirty |= changed,
                    Err(_) => {
                        self.fallback(i, c);
                        dirty = true;
                    }
                }
            }
        }
        dirty
    }
    fn fallback(&mut self, i: usize, c: &mut Catalog) {
        let v = self.0.remove(i);
        c.dirs.remove_root(v.root);
        c.counts[v.root] = 0;
        c.pending.retain(|(_, root)| *root != v.root);
        c.pending.push_front((v.path, v.root));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redacted_journal_records_preserve_parent_ids() {
        let mut bytes = [0u8; 72];
        bytes[..8].copy_from_slice(&456u64.to_le_bytes());
        bytes[8..12].copy_from_slice(&64u32.to_le_bytes());
        bytes[12] = 2;
        bytes[24..32].copy_from_slice(&123u64.to_le_bytes());
        bytes[66] = 60;
        assert!(decode(&bytes, |_, _, _| panic!()).is_err());
        let mut parents = Vec::new();
        let next = decode_records(&bytes, true, |parent, node, _| {
            assert!(node.name.is_empty());
            parents.push(parent);
        })
        .unwrap();
        assert_eq!(next, 456);
        assert_eq!(parents, [123]);
    }
    #[test]
    fn reject_invalid_records() {
        for data in [vec![0; 7], vec![0; 68], vec![255; 80]] {
            assert!(decode(&data, |_, _, _| panic!()).is_err());
        }
    }
    #[test]
    fn directory_rename_and_reuse() {
        let mut tree = Tree::default();
        let root = Path::new(r"C:\");
        let node = |id, name: &str| Node {
            id,
            name: name.into(),
            attrs: FILE_ATTRIBUTE_DIRECTORY,
        };
        tree.append(101, 100, OsStr::new("child")).unwrap();
        tree.append(100, 5, OsStr::new("before")).unwrap();
        tree.finish().unwrap();
        assert_eq!(tree.path(root, 101).unwrap(), root.join("before/child"));
        tree.event(5, node(100, "before"), USN_REASON_RENAME_OLD_NAME);
        assert!(tree.changes.is_empty());
        tree.event(5, node(100, "after"), USN_REASON_RENAME_NEW_NAME);
        assert_eq!(tree.path(root, 101).unwrap(), root.join("after/child"));
        assert_eq!(tree.iter().count(), 2);
        tree.event(5, node(100, "after"), USN_REASON_FILE_DELETE);
        tree.event(5, node(100 + (1 << 48), "other"), 0);
        assert!(tree.path(root, 101).is_none());
    }
    #[test]
    #[ignore = "requires read access to local NTFS volumes and active journals"]
    fn live_volumes() {
        let _com = possu_files::links::Apartment::init();
        let temp = std::env::temp_dir();
        let root = temp.ancestors().last().unwrap();
        if let Some(drives) = std::env::var_os("POSSU_TEST_DRIVES") {
            for path in std::env::split_paths(&drives) {
                if path == root {
                    continue;
                }
                let mut sample = Catalog::new(vec![(path.clone(), false)], vec![]);
                let mut vols = Volumes::start(&mut sample);
                assert!(vols.active() && !sample.scanning());
                let start = std::time::Instant::now();
                while vols.building() {
                    vols.step(&mut sample);
                }
                vols.poll(&mut sample);
                assert!(vols.active() && sample.counts[0] > 0);
                eprintln!(
                    "{} MFT entries={} elapsed={:?}",
                    path.display(),
                    sample.counts[0],
                    start.elapsed()
                );
            }
        }
        let mut c = Catalog::new(vec![(root.to_owned(), false)], vec![]);
        let mut v = Volume::open(0, root).unwrap();
        let now = std::time::Instant::now();
        while v.build.is_some() {
            v.step(&mut c).unwrap();
        }
        eprintln!(
            "{} MFT entries={} elapsed={:?}",
            root.display(),
            c.counts[0],
            now.elapsed()
        );
        assert!(c.dirs.contains(temp.as_path()));
        let path = temp.join(format!("possu-mft-{}.txt", std::process::id()));
        let renamed = path.with_extension("test");
        let exists = |c: &Catalog, p: &Path| {
            c.dirs
                .get(temp.as_path())
                .unwrap()
                .records
                .iter()
                .any(|r| r.file == p.file_name().unwrap())
        };
        for n in 0..3 {
            match n {
                0 => {
                    fs::File::create_new(&path).unwrap();
                }
                1 => fs::rename(&path, &renamed).unwrap(),
                _ => fs::remove_file(&renamed).unwrap(),
            }
            for _ in 0..100 {
                v.poll(&mut c).unwrap();
                if exists(&c, &path) == (n == 0) && exists(&c, &renamed) == (n == 1) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            assert_eq!(exists(&c, &path), n == 0);
            assert_eq!(exists(&c, &renamed), n == 1);
        }
        let before = temp.join(format!("possu-tree-{}", std::process::id()));
        let after = before.with_extension("moved");
        fs::create_dir(&before).unwrap();
        fs::write(before.join("child.txt"), b"test").unwrap();
        for (i, path) in [&before, &after, &after].into_iter().enumerate() {
            if i == 1 {
                fs::rename(&before, &after).unwrap();
            }
            if i == 2 {
                fs::remove_dir_all(&after).unwrap();
            }
            for _ in 0..100 {
                v.poll(&mut c).unwrap();
                while c.scanning() {
                    c.step();
                }
                if c.dirs.contains(path.as_path()) == (i != 2) {
                    break;
                }
            }
            assert_eq!(c.dirs.contains(path.as_path()), i != 2);
            if i > 0 {
                assert!(!c.dirs.contains(before.as_path()));
            }
        }
        v.journal_id ^= 1;
        let mut volumes = Volumes(vec![v]);
        volumes.poll(&mut c);
        assert!(!volumes.active() && c.scanning() && c.counts[0] == 0);
    }
}
