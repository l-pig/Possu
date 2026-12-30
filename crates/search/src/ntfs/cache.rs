//! Per-volume snapshots. A checkpoint always pairs the directory tree with
//! the exact next USN, never the current end of the system journal.
use super::*;
use std::{
    ffi::OsStr,
    io::{Read, Write},
    time::{Duration, Instant},
};

// A directory walk and an MFT enumeration may see different files.
// Version 03 rebuilds extension-only shortcut classifications once.
fn magic(unprivileged: bool) -> &'static [u8; 8] {
    if unprivileged {
        b"POSSUD03"
    } else {
        b"POSSUM03"
    }
}
const MAX: usize = 512 * 1024 * 1024;
const PERIOD: Duration = Duration::from_secs(15 * 60);
const FOLDER: u8 = 1;
const HIDDEN: u8 = 2;
const CHILD: u8 = 4;
const META: u8 = 8;
const LINK: u8 = 16;
const FILE: u8 = 32;

// The same .lnk suffix may represent any of the three groups. Store its
// indexed kind in the existing flags byte, independently of child traversal.
fn kind_flags(kind: Kind) -> u8 {
    match kind {
        Kind::App => 0,
        Kind::Folder => FOLDER,
        Kind::File => FILE,
    }
}

fn cached_kind(flags: u8) -> io::Result<Kind> {
    match flags & (FOLDER | FILE) {
        0 => Ok(Kind::App),
        FOLDER => Ok(Kind::Folder),
        FILE => Ok(Kind::File),
        _ => Err(invalid()),
    }
}

pub fn location() -> Option<PathBuf> {
    possu_platform::paths::index_cache()
}
fn cache_file(base: &Path, root: &Path, unprivileged: bool) -> PathBuf {
    let mode = if unprivileged { "directory" } else { "volume" };
    base.join(format!(
        "{}-{mode}.idx",
        root.to_string_lossy().chars().next().unwrap()
    ))
}

#[derive(Default)]
pub(super) struct State {
    pub restored: bool,
    checkpoint: Option<(Instant, i64)>,
}
fn string(buf: &mut Vec<u8>, s: &OsStr) -> io::Result<()> {
    let start = buf.len();
    buf.extend([0, 0]);
    for u in name_units(s) {
        buf.extend(u.to_le_bytes());
    }
    let n = u16::try_from((buf.len() - start - 2) / 2).map_err(|_| invalid())?;
    buf[start..start + 2].copy_from_slice(&n.to_le_bytes());
    Ok(())
}
// Keep enough space for the largest u16-length UTF-16 field across a
// block boundary. Only publish decoded directories after checking the footer.
struct Reader<R> {
    input: R,
    data: Vec<u8>,
    pos: usize,
    unread: usize,
    crc: crc32fast::Hasher,
}
impl<R: Read> Reader<R> {
    fn new(input: R, unread: usize) -> Self {
        Self {
            input,
            data: Vec::with_capacity(256 * 1024),
            pos: 0,
            unread,
            crc: crc32fast::Hasher::new(),
        }
    }
    fn remaining(&self) -> usize {
        self.data.len() - self.pos + self.unread
    }
    fn take_bytes(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.data.len() - self.pos < n {
            if n > self.remaining() || n > self.data.capacity() {
                return Err(invalid());
            }
            let left = self.data.len() - self.pos;
            self.data.copy_within(self.pos.., 0);
            self.pos = 0;
            let size = self.unread.min(self.data.capacity() - left);
            self.data.resize(left + size, 0);
            self.input.read_exact(&mut self.data[left..])?;
            self.crc.update(&self.data[left..]);
            self.unread -= size;
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.data[start..self.pos])
    }
    fn finish(mut self) -> io::Result<()> {
        let mut footer = [0; 4];
        self.input.read_exact(&mut footer)?;
        if self.remaining() != 0
            || self.crc.finalize() != u32::from_le_bytes(footer)
            || self.input.read(&mut [0])? != 0
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.take_bytes(N)?.try_into().unwrap())
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }
    fn string(&mut self, component: bool) -> io::Result<OsString> {
        let n = u16::from_le_bytes(self.bytes()?) as usize;
        if n == 0 || (component && n > 255) {
            return Err(invalid());
        }
        let data = self.take_bytes(n * 2)?;
        let mut short = [0u16; 255];
        let mut long;
        let units = if n <= short.len() {
            &mut short[..n]
        } else {
            long = vec![0; n];
            &mut long[..]
        };
        for (ch, pair) in units.iter_mut().zip(data.as_chunks::<2>().0) {
            *ch = u16::from_le_bytes([pair[0], pair[1]]);
            if *ch == 0 || (component && matches!(*ch, 47 | 58 | 92)) {
                return Err(invalid());
            }
        }
        if component && (units == [46] || units == [46, 46]) {
            return Err(invalid());
        }
        Ok(name_from_units(units))
    }
}
fn rules_key(rules: &[String]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for rule in rules {
        h.update(rule.as_bytes());
        h.update(&[0]);
    }
    h.finalize()
}

impl Volume {
    fn encode(&self, c: &Catalog, output: &mut impl Write) -> io::Result<usize> {
        if self.build.is_some() || c.pending.iter().any(|(_, i)| *i == self.root) {
            return Err(invalid());
        }
        // Flush complete records only, so string() can still backfill its length.
        const BLOCK: usize = 256 * 1024;
        let mut buf = Vec::with_capacity(BLOCK);
        let mut written = 0;
        let mut crc = crc32fast::Hasher::new();
        buf.extend(magic(self.unprivileged));
        buf.extend(self.serial.to_le_bytes());
        buf.extend(self.journal_id.to_le_bytes());
        buf.extend(self.next.to_le_bytes());
        buf.extend(rules_key(&c.rules).to_le_bytes());
        // Store only reachable, non-excluded names. The directory stream is
        // breadth-first, so names and parent paths need not be duplicated.
        // Borrow individual names from the USN tree rather than building a
        // second table of fully materialized paths for every checkpoint.
        let ids: HashMap<_, _> = self
            .tree
            .iter()
            .map(|(id, parent, name)| {
                let parent = if root_id(parent) { 5 } else { parent };
                ((parent, name), id)
            })
            .collect();
        let mut queue = VecDeque::from([(5, self.path.clone())]);
        let mut count = 0;
        while let Some((parent, path)) = queue.pop_front() {
            let dir = c.dirs.get(path.as_path()).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "directory absent from catalog")
            })?;
            if dir.root != self.root {
                return Err(invalid());
            }
            if buf.len() >= BLOCK {
                emit(output, &mut buf, &mut written, &mut crc)?;
            }
            buf.extend((dir.records.len() as u32).to_le_bytes());
            count += dir.records.len();
            let mut links = dir.links.iter().peekable();
            for (i, r) in dir.records.iter().enumerate() {
                let mut flags = kind_flags(r.kind) | if r.hidden { HIDDEN } else { 0 };
                let mut child = None;
                if r.kind == Kind::Folder && r.descend {
                    let sub = path.join(r.file);
                    // A parent listing can include an inaccessible directory
                    // with no readable ID or children. Keep its name as a
                    // leaf, but never drop indexed descendants to save a cache.
                    if let Some(folder) = c.dirs.get(&sub) {
                        let id = match ids.get(&(parent, r.file)) {
                            Some(&id) => Some(id),
                            None if folder.records.len() == 0 => directory_id(&sub).ok(),
                            None => Some(directory_id(&sub)?),
                        };
                        if let Some(id) = id {
                            child = Some(id);
                            flags |= CHILD;
                            queue.push_back((id, sub));
                        }
                    }
                }
                if r.modified != 0 {
                    flags |= META;
                }
                let target = links.next_if(|(idx, _)| *idx == i);
                if target.is_some() {
                    flags |= LINK;
                }
                buf.push(flags);
                string(&mut buf, r.file)?;
                if let Some(id) = child {
                    buf.extend(id.to_le_bytes());
                }
                if flags & META != 0 {
                    buf.extend(r.bytes.to_le_bytes());
                    buf.extend(r.modified.to_le_bytes());
                }
                if let Some((_, p)) = target {
                    string(&mut buf, p.as_os_str())?;
                }
                if buf.len() >= BLOCK {
                    emit(output, &mut buf, &mut written, &mut crc)?;
                }
            }
        }
        if count != c.counts[self.root] {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("reached {count} expected {}", c.counts[self.root]),
            ));
        }
        emit(output, &mut buf, &mut written, &mut crc)?;
        output.write_all(&crc.finalize().to_le_bytes())?;
        Ok(written + 4)
    }

    fn restore(&mut self, c: &mut Catalog, path: &Path) -> io::Result<()> {
        let file = fs::File::open(path)?;
        let meta = file.metadata()?;
        let age = meta
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .unwrap_or_default()
            .min(PERIOD);
        if meta.len() > MAX as u64 {
            return Err(invalid());
        }
        let payload = (meta.len() as usize).checked_sub(4).ok_or_else(invalid)?;
        let mut r = Reader::new(file, payload);
        if &r.bytes::<8>()? != magic(self.unprivileged)
            || r.u32()? != self.serial
            || r.u64()? != self.journal_id
        {
            return Err(invalid());
        }
        let next = i64::from_le_bytes(r.bytes()?);
        let log = journal(&self.file)?;
        if r.u32()? != rules_key(&c.rules)
            || log.id != self.journal_id
            || next < log.first.max(log.lowest)
            || next > log.next
        {
            return Err(invalid());
        }
        let mut dirs = packed::Snapshot::new(self.root, payload);
        let mut tree = Tree::default();
        // The directory stream follows the exact order of CHILD records.
        // Reuse the path already packed for each parent, retaining only a
        // 32-bit parent row for each queued child, never another full path.
        let mut parents = VecDeque::<u32>::new();
        let mut path = self.path.clone();
        let mut row = 0u32;
        let mut count = 0;
        loop {
            let mut parent_row = None;
            let parent = if row == 0 {
                5
            } else {
                let Some(index) = parents.pop_front() else {
                    break;
                };
                let branch = &tree.branches[row as usize - 1];
                parent_row = Some(index);
                path = dirs.path(index);
                path.push(tree.name(branch));
                if path.as_os_str().len() > 32767 * 3 {
                    return Err(invalid());
                }
                branch.id
            };
            let n = r.u32()? as usize;
            if n > r.remaining() / 5 {
                return Err(invalid());
            }
            let mut dir = Directory::new(&path, self.root);
            for i in 0..n {
                let flags = r.bytes::<1>()?[0];
                let name = r.string(true)?;
                let kind = cached_kind(flags)?;
                if flags & CHILD != 0 {
                    let id = r.u64()?;
                    if kind != Kind::Folder || root_id(id) {
                        return Err(invalid());
                    }
                    tree.append(id, parent, &name)?;
                    parents.push_back(row);
                }
                let mut rec = Record::new(name, kind);
                rec.hidden = flags & HIDDEN != 0;
                rec.descend = flags & CHILD != 0;
                if flags & META != 0 {
                    rec.bytes = r.u64()?;
                    rec.modified = r.u64()?;
                }
                if flags & LINK != 0 {
                    let target = PathBuf::from(r.string(false)?);
                    if kind != Kind::App || !target.is_absolute() || !rec.key.ends_with(".lnk") {
                        return Err(invalid());
                    }
                    dir.add_link((i, target));
                }
                dir.records.push(rec);
            }
            count += n;
            if !dirs.append(dir, parent_row) {
                return Err(invalid());
            }
            row += 1;
        }
        r.finish()?;
        tree.finish()?;
        if !dirs.finish() {
            return Err(invalid());
        }
        // Do not expose partially decoded records or stale results on failure.
        self.next = next;
        if self.buf.len() > 128 * 1024 {
            self.buf = Vec::new();
        }
        self.tree = tree;
        self.build = None;
        c.dirs.snapshots.push(dirs);
        c.counts[self.root] = count;
        let mut _batches = 0;
        while self.next < log.next {
            _batches += 1;
            self.poll(c)?;
        }
        #[cfg(debug_assertions)]
        eprintln!(
            "Possu cache: {} restored, {} USN batches replayed",
            self.path.display(),
            _batches
        );
        self.cache = State {
            restored: true,
            checkpoint: Some((
                Instant::now().checked_sub(age).unwrap_or_else(Instant::now),
                next,
            )),
        };
        Ok(())
    }
}

fn emit(
    output: &mut impl Write,
    buf: &mut Vec<u8>,
    written: &mut usize,
    crc: &mut crc32fast::Hasher,
) -> io::Result<()> {
    if buf.len() > MAX - 4 - *written {
        return Err(invalid());
    }
    output.write_all(buf)?;
    crc.update(buf);
    *written += buf.len();
    buf.clear();
    Ok(())
}

fn replace<T>(path: &Path, encode: impl FnOnce(&mut fs::File) -> io::Result<T>) -> io::Result<T> {
    let temp = path.with_extension("idx.tmp");
    let mut f = fs::File::create_new(&temp).or_else(|e| {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(e);
        }
        fs::remove_file(&temp)?;
        fs::File::create_new(&temp)
    })?;
    let result = (|| {
        let value = encode(&mut f)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)?;
        Ok(value)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
impl Volumes {
    pub fn restore(&mut self, c: &mut Catalog, base: &Path) {
        for v in &mut self.0 {
            let next = v.next;
            if let Err(_error) = v.restore(c, &cache_file(base, &v.path, v.unprivileged)) {
                #[cfg(debug_assertions)]
                eprintln!(
                    "Possu cache: {} could not restore: {_error}",
                    v.path.display()
                );
                if v.build.is_some() {
                    continue;
                }
                c.dirs.remove_root(v.root);
                c.pending.retain(|(_, root)| *root != v.root);
                c.counts[v.root] = 0;
                v.tree = Tree::default();
                v.build = Some(Build::default());
                v.next = next;
            }
        }
    }
    pub fn can_unload(&self, roots: usize, base: &Path) -> bool {
        // Never discard a fallback scan, an incomplete build or an unsaved volume.
        roots != 0
            && self.0.len() == roots
            && self.0.iter().all(|v| {
                v.build.is_none()
                    && v.cache.checkpoint.is_some_and(|(_, next)| next >= 0)
                    && cache_file(base, &v.path, v.unprivileged).is_file()
            })
    }
    pub fn restored(&self) -> HashSet<PathBuf> {
        self.0
            .iter()
            .filter(|v| v.cache.restored)
            .map(|v| v.path.clone())
            .collect()
    }
    pub fn checkpoint(&mut self, c: &Catalog, base: &Path) {
        for v in &mut self.0 {
            if v.build.is_some()
                || c.pending.iter().any(|(_, i)| *i == v.root)
                || v.cache
                    .checkpoint
                    .is_some_and(|(at, n)| at.elapsed() < PERIOD || n == v.next)
            {
                continue;
            }
            let result = fs::create_dir_all(base).and_then(|()| {
                replace(&cache_file(base, &v.path, v.unprivileged), |file| {
                    v.encode(c, file)
                })
            });
            let saved = if result.is_ok() { v.next } else { -1 };
            #[cfg(debug_assertions)]
            match result {
                Ok(n) => eprintln!("Possu cache: {} saved {} bytes", v.path.display(), n),
                Err(e) => eprintln!("Possu cache: {} write failed: {e}", v.path.display()),
            }
            v.cache.checkpoint = Some((Instant::now(), saved));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn streaming_cache_boundaries() {
        let mut blob = vec![7; 256 * 1024 - 1];
        let name = OsString::from("跨块😀");
        string(&mut blob, &name).unwrap();
        let len = blob.len();
        blob.extend(crc32fast::hash(&blob).to_le_bytes());
        let check = |bytes: &[u8]| -> io::Result<()> {
            let mut r = Reader::new(bytes, len);
            r.take_bytes(256 * 1024 - 1)?;
            assert_eq!(r.string(true)?, name);
            r.finish()
        };
        check(&blob).unwrap();
        assert!(check(&blob[..len + 3]).is_err());
        blob[0] ^= 1;
        assert!(check(&blob).is_err());
        blob[0] ^= 1;
        blob.push(0);
        assert!(check(&blob).is_err());
    }

    use super::*;
    #[test]
    fn shortcut_kinds_survive_checkpoint_flags() {
        for kind in [Kind::App, Kind::File, Kind::Folder] {
            let flags = kind_flags(kind) | HIDDEN | META;
            assert_eq!(cached_kind(flags).unwrap(), kind);
            assert_eq!(flags & CHILD, 0);
        }
        assert!(cached_kind(FILE | FOLDER).is_err());
        assert_ne!(magic(true), b"POSSUD02");
        assert_ne!(magic(false), b"POSSUM02");
    }

    #[test]
    fn cache_isolated_by_access_mode() {
        let root = Path::new("C:/");
        let base = Path::new("cache");
        assert_ne!(magic(true), magic(false));
        assert_eq!(cache_file(base, root, true), base.join("C-directory.idx"));
        assert_eq!(cache_file(base, root, false), base.join("C-volume.idx"));
    }

    #[test]
    fn names_roundtrip_and_truncation() {
        let name = name_from_units(&[0xd800, 0x4e2d, 0x6587]);
        let mut bytes = vec![];
        string(&mut bytes, &name).unwrap();
        assert_eq!(
            Reader::new(bytes.as_slice(), bytes.len())
                .string(true)
                .unwrap(),
            name
        );
        bytes.pop();
        assert!(
            Reader::new(bytes.as_slice(), bytes.len())
                .string(true)
                .is_err()
        );
        for bad in ["", "..", "a/b", r"..\file", "C:"] {
            bytes.clear();
            string(&mut bytes, OsStr::new(bad)).unwrap();
            assert!(
                Reader::new(bytes.as_slice(), bytes.len())
                    .string(true)
                    .is_err()
            );
        }
    }

    #[test]
    #[ignore = "reads existing local drive snapshots without replacing them"]
    fn check_restored_snapshots() {
        let base = location().unwrap();
        let roots: Vec<_> = (b'A'..=b'Z')
            .map(|letter| (PathBuf::from(format!("{}:\\", letter as char)), false))
            .filter(|(p, _)| {
                [true, false]
                    .into_iter()
                    .any(|mode| cache_file(&base, p, mode).exists())
            })
            .collect();
        let mut c = Catalog::new(
            roots.clone(),
            vec![format!(
                "{}/",
                base.to_string_lossy().replace('\\', "/").to_lowercase()
            )],
        );
        let mut vs = Volumes::start(&mut c);
        let at = Instant::now();
        assert!(!roots.is_empty());
        assert_eq!(vs.0.len(), roots.len());
        vs.restore(&mut c, &base);
        assert_eq!(vs.restored().len(), roots.len());
        while c.scanning() {
            vs.scan_step(&mut c);
        }
        c.compact_index();
        eprintln!(
            "restored {} ordinary volumes in {:?}",
            vs.unprivileged().len(),
            at.elapsed()
        );
        for v in &vs.0 {
            let result = v.encode(&c, &mut io::sink());
            eprintln!("{} {result:?}", v.path.display());
            result.unwrap();
        }
    }
    #[test]
    #[ignore = "requires a readable NTFS volume with an active journal"]
    fn live_cache() {
        let temp = std::env::temp_dir();
        let root = temp.ancestors().last().unwrap().to_owned();
        let base = temp.join(format!("possu-cache-test-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let result = std::panic::catch_unwind(|| {
            let path;
            let old = base.join("before.txt");
            let new = base.join("改名.txt");
            fs::write(&old, b"test").unwrap();
            let init = || {
                let mut c = Catalog::new(vec![(root.clone(), false)], vec![]);
                let vs = Volumes::start(&mut c);
                assert!(vs.active());
                (c, vs)
            };
            {
                let (mut c, mut vs) = init();
                while vs.building() {
                    vs.step(&mut c);
                }
                assert!(vs.active());
                assert!(!vs.can_unload(1, &base));
                vs.checkpoint(&c, &base);
                path = cache_file(&base, &root, vs.unprivileged().contains(&root));
                assert!(path.is_file());
                assert!(vs.can_unload(1, &base));
                assert!(!vs.can_unload(2, &base));
            }
            // A failed streaming write must not replace the last valid snapshot.
            let failed: io::Result<()> = replace(&path, |f| {
                f.write_all(b"partial")?;
                Err(invalid())
            });
            assert!(failed.is_err());
            assert!(!path.with_extension("idx.tmp").exists());
            fs::rename(&old, &new).unwrap();
            fs::create_dir(base.join("added")).unwrap();
            fs::write(base.join("added/file.txt"), b"test").unwrap();
            let (mut c, mut vs) = init();
            vs.restore(&mut c, &base);
            assert!(vs.restored().contains(&root));
            assert!(vs.can_unload(1, &base));
            while c.scanning() {
                vs.scan_step(&mut c);
            }
            assert!(
                c.dirs
                    .get(base.as_path())
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.file == "改名.txt")
            );
            assert!(
                !c.dirs
                    .get(base.as_path())
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.file == "before.txt")
            );
            assert!(c.dirs.contains(base.join("added").as_path()));
            // The new directory must have a usable ID in a subsequent checkpoint.
            replace(&path, |f| vs.0[0].encode(&c, f)).unwrap();
            drop((c, vs));
            fs::rename(base.join("added"), base.join("moved")).unwrap();
            fs::write(base.join("moved/second.txt"), b"two").unwrap();
            let (mut c, mut vs) = init();
            vs.restore(&mut c, &base);
            assert!(vs.restored().contains(&root));
            while c.scanning() {
                vs.scan_step(&mut c);
            }
            assert!(!c.dirs.contains(&base.join("added")));
            assert!(
                c.dirs
                    .get(&base.join("moved"))
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.file == "second.txt")
            );
            drop((c, vs));
            let (mut c, mut vs) = init();
            let v = &mut vs.0[0];
            v.serial ^= 1;
            assert!(v.restore(&mut c, &path).is_err());
            v.serial ^= 1;
            c.rules.push("skip/".into());
            assert!(v.restore(&mut c, &path).is_err());
            c.rules.clear();
            let mut bytes = fs::read(&path).unwrap();
            bytes[31] ^= 1;
            replace(&path, |f| f.write_all(&bytes)).unwrap();
            vs.restore(&mut c, &base);
            assert!(vs.building() && c.dirs.iter().next().is_none());
            assert!(!vs.can_unload(1, &base));
        });
        fs::remove_dir_all(base).unwrap();
        result.unwrap();
    }
}
