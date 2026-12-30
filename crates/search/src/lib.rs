#![cfg(windows)]
#![deny(unsafe_code)]
//! Search catalog, ranking, compact storage and Windows NTFS indexing.
use possu_files::redirected;
mod applications;
pub mod browse;
mod index;
#[cfg(feature = "native-index")]
pub mod ntfs;
pub mod snapshots;
pub mod watch;
pub use index::Index;
mod packed;
mod pattern;
pub use pattern::SearchMode;
use std::{
    collections::{BinaryHeap, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    App,
    File,
    Folder,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
    pub modified: String,
}

impl Entry {
    pub fn is_shortcut(&self) -> bool {
        self.path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    }

    pub fn new(path: PathBuf, kind: Kind) -> Self {
        let name = if kind == Kind::App {
            path.file_stem()
        } else {
            path.file_name()
        }
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
        Self {
            name,
            path,
            kind,
            bytes: 0,
            modified: String::new(),
        }
    }
}

// A star spans any number of characters, including path separators.
fn wildcard(pattern: &str, value: &str) -> bool {
    let mut chunks = pattern.split('*');
    let prefix = chunks.next().unwrap();
    let Some(mut rest) = value.strip_prefix(prefix) else {
        return false;
    };
    let Some(suffix) = chunks.next_back() else {
        return rest.is_empty();
    };
    let Some(mid) = rest.strip_suffix(suffix) else {
        return false;
    };
    rest = mid;
    for part in chunks {
        let Some((_, tail)) = rest.split_once(part) else {
            return false;
        };
        rest = tail;
    }
    true
}

fn classify(name: &std::ffi::OsStr, is_dir: bool) -> Kind {
    if is_dir {
        Kind::Folder
    } else if Path::new(&name).extension().is_some_and(|ext| {
        ["lnk", "exe", "url"]
            .iter()
            .any(|s| ext.eq_ignore_ascii_case(s))
    }) {
        Kind::App
    } else {
        Kind::File
    }
}
fn excluded(path: &std::path::Path, is_dir: bool, rules: &[String]) -> bool {
    if path
        .file_name()
        .unwrap_or_default()
        .eq_ignore_ascii_case("desktop.ini")
    {
        return true;
    }
    if !rules.is_empty() {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if rules.iter().any(|rule| {
            if rule.ends_with('/') && !is_dir {
                return false;
            }
            let pattern = rule.trim_end_matches('/');
            if pattern.contains('/') {
                wildcard(
                    pattern,
                    &path.to_string_lossy().replace('\\', "/").to_lowercase(),
                )
            } else {
                wildcard(pattern, &name)
            }
        }) {
            return true;
        }
    }
    false
}
// Store parent directories once. Only the visible hits need a full path,
// formatted timestamp, and separate display string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Record<F = std::ffi::OsString, K = Box<str>> {
    key: K,
    file: F,
    kind: Kind,
    bytes: u64,
    hidden: bool,
    descend: bool,
    traversal_only: bool,
    modified: u64,
}

impl Record {
    fn new(file: std::ffi::OsString, kind: Kind) -> Self {
        let key = file.to_string_lossy().to_lowercase().into_boxed_str();
        Self {
            key,
            file,
            kind,
            bytes: 0,
            hidden: false,
            descend: false,
            traversal_only: false,
            modified: 0,
        }
    }
}
impl Record<std::ffi::OsString, ()> {
    fn visible(&self, parent: &Path) -> Entry {
        let item = Entry::new(parent.join(&self.file), self.kind);
        if self.modified == 0 {
            if let Ok(meta) = fs::symlink_metadata(&item.path) {
                Entry {
                    bytes: meta.len(),
                    modified: stamp(possu_platform::metadata::modified(&meta)),
                    ..item
                }
            } else {
                item
            }
        } else {
            Entry {
                bytes: self.bytes,
                modified: stamp(self.modified),
                ..item
            }
        }
    }
}

#[derive(Default)]
struct Links(Vec<(usize, PathBuf)>);

#[derive(Default)]
struct Directory {
    records: packed::Records,
    links: Option<Box<Links>>,
    root: usize,
}

// The path prefix is the sole key, including for borrowed Path lookups.
// Replace whole directories on changes so a key is never mutated in the set.
impl std::borrow::Borrow<Path> for Directory {
    fn borrow(&self) -> &Path {
        self.records.path()
    }
}
impl PartialEq for Directory {
    fn eq(&self, other: &Self) -> bool {
        self.records.path() == other.records.path()
    }
}
impl Eq for Directory {}
impl std::hash::Hash for Directory {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.records.path().hash(state);
    }
}
impl Directory {
    fn new(path: &Path, root: usize) -> Self {
        Self {
            records: packed::Records::new(path),
            root,
            links: None,
        }
    }

    fn view(&self) -> DirectoryView<'_> {
        DirectoryView {
            path: DirectoryPath::Live(self.records.path()),
            records: self.records.view(),
            root: self.root,
            links: self.links.as_ref().map_or(&[], |links| &links.0),
        }
    }
    fn shortcut_kind(
        &mut self,
        name: &std::ffi::OsStr,
        kind: Kind,
        attrs: possu_files::Attributes,
    ) -> Kind {
        if kind != Kind::App
            || !attrs.can_read()
            || !Path::new(name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            return kind;
        }
        use possu_files::links::{Shortcut, inspect};
        match inspect(&self.records.path().join(name)) {
            Some(Shortcut::Folder) => Kind::Folder,
            Some(Shortcut::File) => Kind::File,
            Some(Shortcut::Application(Some(target))) => {
                self.add_link((self.records.len(), target));
                Kind::App
            }
            // Preserve independent launch modes and opaque Shell entries.
            Some(Shortcut::Application(None)) | None => kind,
        }
    }

    fn add_link(&mut self, link: (usize, PathBuf)) {
        self.links.get_or_insert_default().0.push(link);
    }
}

#[derive(Clone, Copy)]
enum DirectoryPath<'a> {
    Live(&'a Path),
    #[cfg(any(feature = "native-index", test))]
    Packed(&'a packed::Snapshot, u32),
}
impl<'a> DirectoryPath<'a> {
    fn resolve(self) -> std::borrow::Cow<'a, Path> {
        match self {
            Self::Live(path) => std::borrow::Cow::Borrowed(path),
            #[cfg(any(feature = "native-index", test))]
            Self::Packed(snapshot, i) => std::borrow::Cow::Owned(snapshot.path(i)),
        }
    }
}
struct DirectoryView<'a> {
    path: DirectoryPath<'a>,
    records: packed::Slice<'a>,
    root: usize,
    links: &'a [(usize, PathBuf)],
}
#[derive(Default)]
struct Directories {
    live: HashSet<Directory>,
    #[cfg(any(feature = "native-index", test))]
    snapshots: Vec<packed::Snapshot>,
}
impl Directories {
    fn get(&self, path: &Path) -> Option<DirectoryView<'_>> {
        if let Some(d) = self.live.get(path) {
            return Some(d.view());
        }
        #[cfg(any(feature = "native-index", test))]
        for snapshot in &self.snapshots {
            if let Some(view) = snapshot.get(path) {
                return Some(view);
            }
        }
        None
    }
    fn contains(&self, path: &Path) -> bool {
        self.get(path).is_some()
    }
    fn take(&mut self, path: &Path) -> Option<Directory> {
        if let Some(d) = self.live.take(path) {
            return Some(d);
        }
        #[cfg(any(feature = "native-index", test))]
        for snapshot in &mut self.snapshots {
            if let Some(d) = snapshot.take(path) {
                return Some(d);
            }
        }
        None
    }
    #[cfg(test)]
    fn iter(&self) -> impl Iterator<Item = DirectoryView<'_>> {
        let live = self.live.iter().map(Directory::view);
        #[cfg(any(feature = "native-index", test))]
        let live = live.chain(self.snapshots.iter().flat_map(|s| s.iter()));
        live
    }
    #[cfg(feature = "native-index")]
    fn remove_root(&mut self, root: usize) {
        self.live.retain(|d| d.root != root);
        self.snapshots.retain(|s| s.root != root);
    }
}

#[derive(Default)]
pub struct Catalog {
    roots: Vec<(PathBuf, bool)>,
    rules: Vec<String>,
    dirs: Directories,
    pending: VecDeque<(PathBuf, usize)>,
    counts: Vec<usize>,
    home: Option<HashMap<PathBuf, bool>>,
    priority: HashSet<PathBuf>,
    home_only: bool,
}

impl Catalog {
    pub fn new(roots: Vec<(PathBuf, bool)>, rules: Vec<String>) -> Self {
        let pending = roots
            .iter()
            .enumerate()
            .map(|(i, (p, _))| (p.clone(), i))
            .collect();
        Self {
            counts: vec![0; roots.len()],
            roots,
            rules,
            pending,
            ..Default::default()
        }
    }
    // Known folders determine recommendations only. Never add new scan roots
    // here: disabled volumes and exclusion rules must still apply.
    pub fn set_home(&mut self, folders: Vec<(PathBuf, bool)>) {
        self.priority = folders
            .iter()
            .flat_map(|(path, _)| path.ancestors().map(Path::to_owned))
            .collect();
        let mut home: HashMap<_, _> = folders.into_iter().collect();
        // Most directories live outside the start menu. Walk only menu
        // descendants on warm startup, where all child links already exist.
        let mut menus: Vec<_> = home
            .iter()
            .filter(|(_, menu)| **menu)
            .map(|(p, _)| p.clone())
            .collect();
        while let Some(dir) = menus.pop() {
            if let Some(d) = self.dirs.get(dir.as_path()) {
                for name in d.records.children() {
                    let child = dir.join(name);
                    if home.insert(child.clone(), true) != Some(true) {
                        menus.push(child.clone());
                    }
                }
            }
        }
        // Retry unresolved launcher targets after cache validation. Taskbar links
        // participate in full search only, never in home recommendations.
        #[cfg(feature = "native-index")]
        if !self.dirs.snapshots.is_empty() {
            let taskbar = possu_platform::paths::pinned_apps();
            for path in home.keys().chain(taskbar.iter()) {
                let Some(folder) = self.dirs.get(path) else {
                    continue;
                };
                let mut recovered = Vec::new();
                for (i, r) in folder.records.iter().enumerate() {
                    if r.kind != Kind::App
                        || !r.key.text(&mut String::new()).ends_with(".lnk")
                        || folder.links.binary_search_by_key(&i, |v| v.0).is_ok()
                    {
                        continue;
                    }
                    let link = path.join(r.file);
                    if fs::symlink_metadata(&link)
                        .is_ok_and(|m| m.is_file() && possu_files::attributes(&m).can_read())
                        && let Some(target) = possu_files::links::target(&link)
                    {
                        recovered.push((i, target));
                    }
                }
                if !recovered.is_empty()
                    && let Some(mut dir) = self.dirs.take(path)
                {
                    let links = &mut dir.links.get_or_insert_default().0;
                    links.extend(recovered);
                    links.sort_unstable_by_key(|v| v.0);
                    self.dirs.live.insert(dir);
                }
            }
        }
        self.home = Some(home);
    }
    // A lightweight startup catalog reads only direct home entries and
    // Start Menu descendants. Keep drive ownership for counts and exclusions.
    pub fn limit_to_home(&mut self, folders: &[(PathBuf, bool)]) -> Vec<(PathBuf, bool)> {
        self.home_only = true;
        self.pending.clear();
        let mut watch = Vec::new();
        for (path, menu) in folders {
            let Some(root) = self
                .roots
                .iter()
                .position(|(base, _)| path.starts_with(base))
            else {
                continue;
            };
            if path
                .ancestors()
                .take_while(|p| *p != self.roots[root].0)
                .any(|p| {
                    excluded(p, true, &self.rules)
                        || fs::symlink_metadata(p).map_or(true, |m| !m.is_dir() || redirected(&m))
                })
            {
                continue;
            }
            self.pending.push_back((path.clone(), root));
            watch.push((path.clone(), *menu));
        }
        self.set_home(watch.clone());
        watch
    }
    pub fn counts(&self) -> HashMap<PathBuf, usize> {
        self.roots
            .iter()
            .zip(&self.counts)
            .map(|((root, _), &n)| (root.clone(), n))
            .collect()
    }
    pub fn scanning(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn step(&mut self) {
        let Some((dir, root)) = self.pending.pop_front() else {
            return;
        };
        if self.dirs.contains(dir.as_path()) {
            return;
        }
        // A queued directory may have disappeared or become a junction.
        if dir != self.roots[root].0
            && !(self.home_only && self.priority.contains(&dir))
            && (!dir.parent().is_some_and(|p| self.dirs.contains(p))
                || fs::symlink_metadata(&dir).map_or(true, |m| !m.is_dir() || redirected(&m)))
        {
            return;
        }
        self.read(dir, root);
    }
    fn remove_tree(&mut self, dir: &Path) {
        if let Some(old) = self.dirs.take(dir) {
            self.counts[old.root] -= old.records.len();
            for child in old.records.children() {
                self.remove_tree(&dir.join(child));
            }
        }
    }
    fn read(&mut self, dir: PathBuf, root: usize) {
        if let Some(home) = &mut self.home
            && dir.parent().and_then(|p| home.get(p)) == Some(&true)
        {
            home.insert(dir.clone(), true);
        }
        let old = self.dirs.take(dir.as_path()).unwrap_or_default();
        self.counts[root] -= old.records.len();
        let mut next = Directory::new(&dir, root);
        let mut removed: HashSet<_> = old.records.children().collect();
        if let Ok(children) = fs::read_dir(&dir) {
            for child in children.flatten() {
                let Ok(meta) = child.metadata() else { continue };
                let name = child.file_name();
                if name.eq_ignore_ascii_case("desktop.ini")
                    || (dir.parent().is_none()
                        && (name.eq_ignore_ascii_case("$Recycle.Bin")
                            || name.eq_ignore_ascii_case("System Volume Information")))
                {
                    continue;
                }
                if !self.rules.is_empty() && excluded(&child.path(), meta.is_dir(), &self.rules) {
                    continue;
                }
                let attrs = possu_files::attributes(&meta);
                let descend = meta.is_dir()
                    && !attrs.redirected
                    && (!self.home_only
                        || self
                            .home
                            .as_ref()
                            .is_some_and(|h| h.get(&dir) == Some(&true)));
                if descend {
                    let path = child.path();
                    if !removed.remove(name.as_os_str()) {
                        if self.priority.contains(&path)
                            || self
                                .home
                                .as_ref()
                                .is_some_and(|h| h.get(&dir) == Some(&true))
                        {
                            self.pending.push_front((path.clone(), root));
                        } else {
                            self.pending.push_back((path.clone(), root));
                        }
                    }
                }
                let kind = classify(&name, meta.is_dir());
                let kind = next.shortcut_kind(&name, kind, attrs);
                let traversal_only = self.roots[root].1 && kind != Kind::App;
                if traversal_only && !descend {
                    continue;
                }
                let record = Record {
                    descend,
                    traversal_only,
                    hidden: attrs.hidden,
                    bytes: meta.len(),
                    modified: possu_platform::metadata::modified(&meta),
                    ..Record::new(name, kind)
                };
                next.records.push(record);
            }
        }
        next.records.compact();
        for child in removed {
            self.remove_tree(&dir.join(child));
        }
        self.counts[root] += next.records.len();
        self.dirs.live.replace(next);
    }
    // Re-read only the affected parents. This handles replacements and both
    // sides of a rename without walking the entire volume again.
    pub fn changed(&mut self, paths: Vec<PathBuf>) -> bool {
        let parents: HashSet<_> = paths.iter().filter_map(|p| p.parent()).collect();
        self.refresh_parents(parents)
    }
    fn refresh_parents<'a>(&mut self, parents: impl IntoIterator<Item = &'a Path>) -> bool {
        let mut updated = false;
        for parent in parents {
            if let Some(dir) = self.dirs.get(parent) {
                let root = dir.root;
                if parent != self.roots[root].0
                    && fs::symlink_metadata(parent).map_or(true, |m| redirected(&m))
                {
                    self.remove_tree(parent);
                } else {
                    self.read(parent.to_owned(), root);
                }
                updated = true;
            }
        }
        updated
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Pinned,
    Type(Kind),
}

pub struct Matches {
    pub mode: SearchMode,
    pub error: Option<&'static str>,
    pub entries: Vec<Entry>,
    pub counts: [usize; 4],
}

#[derive(Default)]
struct Query {
    regex: Option<regex::Regex>,
    near_suffix: Option<String>,
    // Compiled once per request. The existing star-only matcher stays allocation-free.
    globs: Vec<(bool, regex::Regex)>,
    terms: Vec<String>,
    extensions: Vec<String>,
    folders: Option<bool>,
    path: bool,
    quoted: bool,
    explicit_executable: bool,
    simple_ascii: bool,
    all_names: bool,
}
impl Query {
    fn parse(input: &str) -> Result<Self, &'static str> {
        let (input, mode, pattern) = pattern::split(input);
        // Remember suffixes before glob compilation consumes the original terms.
        let explicit_executable = [input, pattern].iter().any(|part| {
            part.as_bytes()
                .windows(4)
                .any(|s| s.eq_ignore_ascii_case(b".exe") || s.eq_ignore_ascii_case(b".lnk"))
        });
        let mut query = Self {
            explicit_executable,
            ..Self::default()
        };
        let input = input.to_lowercase().replace('\\', "/");
        for (n, part) in input.split('"').enumerate() {
            if n % 2 != 0 {
                query.quoted = true;
                if !part.is_empty() {
                    query.terms.push(part.to_owned());
                }
                continue;
            }
            for word in part.split_whitespace() {
                if let Some(ext) = word.strip_prefix("ext:") {
                    query
                        .extensions
                        .extend(ext.split(';').map(|s| s.trim_start_matches('.').to_owned()));
                } else if let Some(tail) = word
                    .strip_prefix("folder:")
                    .or_else(|| word.strip_prefix("file:"))
                {
                    query.folders = Some(word.starts_with("folder:"));
                    if !tail.is_empty() {
                        query.terms.push(tail.to_owned())
                    }
                } else {
                    query.terms.push(word.into());
                }
            }
        }
        if mode == SearchMode::Regex {
            query.path = pattern.contains('/');
            query.regex = Some(pattern::compile(pattern, mode)?);
            return Ok(query);
        }
        if mode == SearchMode::Wildcard {
            query.terms.push(pattern.replace('\\', "/"));
        }
        query.path = query
            .terms
            .iter()
            .any(|s| s.contains('/') || s.as_bytes().get(1) == Some(&b':'));
        if mode == SearchMode::Wildcard || query.terms.iter().any(|s| s.contains('?')) {
            let mut plain = Vec::new();
            for term in query.terms {
                if mode == SearchMode::Wildcard || term.contains('?') {
                    let path = term.contains('/') || term.as_bytes().get(1) == Some(&b':');
                    query
                        .globs
                        .push((path, pattern::compile(&term, SearchMode::Wildcard)?));
                } else {
                    plain.push(term)
                }
            }
            query.terms = plain;
        }
        if query.globs.is_empty()
            && let [term] = query.terms.as_slice()
        {
            query.all_names = term == "*";
            query.simple_ascii = !query.path
                && !query.quoted
                && term.is_ascii()
                && !term.is_empty()
                && !term.contains('*')
                && !term.ends_with(".exe")
                && !term.ends_with(".lnk");
        }
        Ok(query)
    }
    fn mode(&self) -> SearchMode {
        if self.near_suffix.is_some() {
            SearchMode::SimilarApp
        } else if self.regex.is_some() {
            SearchMode::Regex
        } else if !self.globs.is_empty() || self.terms.iter().any(|t| t.contains('*')) {
            SearchMode::Wildcard
        } else {
            SearchMode::Text
        }
    }
    // For one ASCII term a byte cannot match part of a multibyte UTF-8
    // character. Reject non-matches before checking for a contiguous match.
    fn rank_ascii(name: &str, term: &str, app: bool) -> Option<u8> {
        if name.len() < term.len() {
            return None;
        }
        if name.starts_with(term) {
            return Some(
                if name.len() == term.len()
                    || (app && name.rsplit_once('.').is_some_and(|(stem, _)| stem == term))
                {
                    0
                } else {
                    1
                },
            );
        }
        let mut bytes = name.bytes();
        if !term.bytes().all(|c| bytes.any(|v| v == c)) {
            return None;
        }
        Some(if name.contains(term) { 2 } else { 3 })
    }
    fn rank(
        &self,
        parent: &str,
        full: &mut String,
        r: &packed::View<'_>,
        name: &str,
    ) -> Option<u8> {
        if self
            .folders
            .is_some_and(|folder| folder != (r.kind == Kind::Folder))
        {
            return None;
        }
        if !self.extensions.is_empty()
            && (r.kind == Kind::Folder
                || !name
                    .rsplit_once('.')
                    .is_some_and(|(_, e)| self.extensions.iter().any(|v| v == e)))
        {
            return None;
        }
        if self.all_names {
            return Some(1);
        }
        if self.simple_ascii {
            return Self::rank_ascii(name, &self.terms[0], r.kind == Kind::App);
        }
        // The launcher displays "Microsoft Edge" for "Microsoft Edge.lnk".
        // Keep matching the stored filename too, for explicit extension patterns.
        fn stem(s: &str) -> Option<&str> {
            s.rsplit_once('.').map(|(base, _)| base)
        }
        let app = r.kind == Kind::App;
        if let Some(suffix) = &self.near_suffix {
            return (app && pattern::near_suffix(stem(name).unwrap_or(name), suffix)).then_some(3);
        }
        if let Some(re) = &self.regex {
            let file = r.file.to_string_lossy();
            let target = if self.path {
                full.truncate(parent.len());
                full.push_str(&file);
                full.as_str()
            } else {
                &file
            };
            return (re.is_match(target)
                || (app && !self.path && stem(target).is_some_and(|s| re.is_match(s))))
            .then_some(1);
        }
        for (path, glob) in &self.globs {
            let target = if *path {
                full.truncate(parent.len());
                full.push_str(name);
                full.as_str()
            } else {
                name
            };
            if !(glob.is_match(target)
                || (app && !path && stem(target).is_some_and(|s| glob.is_match(s))))
            {
                return None;
            }
        }
        let mut rank = u8::from(!self.globs.is_empty());
        for term in &self.terms {
            let target = if term.contains('/') || term.as_bytes().get(1) == Some(&b':') {
                if !term.contains('*') && parent.contains(term) {
                    continue;
                }
                full.truncate(parent.len());
                full.push_str(name);
                full.as_str()
            } else {
                name
            };
            let part = if term.contains('*') {
                if !(wildcard(term, target)
                    || (app && !self.path && stem(name).is_some_and(|s| wildcard(term, s))))
                {
                    return None;
                }
                1
            } else if target == term
                || (r.kind == Kind::App
                    && name.rsplit_once('.').is_some_and(|(stem, _)| stem == term))
            {
                0
            } else if target.starts_with(term) {
                1
            } else if target.contains(term) {
                2
            } else if !term.ends_with(".exe")
                && !term.ends_with(".lnk")
                && !self.quoted
                && !self.path
                && self.globs.is_empty()
                && self.terms.len() == 1
                && !term.contains(' ')
            {
                let mut chars = name.chars();
                if !term.chars().all(|c| chars.any(|v| v == c)) {
                    return None;
                }
                3
            } else {
                return None;
            };
            rank = rank.max(part);
        }
        Some(rank)
    }
}

// Only candidates that can enter the page heap or the application dedup
// table own strings. No reference to a completed mapping window escapes.
pub type Boost<'a> = dyn Fn(&Path, &std::ffi::OsStr) -> u16 + 'a;
type Priority = (bool, u16, u8, bool, std::cmp::Reverse<u64>);
#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Hit {
    priority: Priority,
    key: Box<str>,
    dir: PathBuf,
    record: Record<std::ffi::OsString, ()>,
}
fn offer(heap: &mut BinaryHeap<Hit>, capacity: usize, hit: Hit) {
    if heap.len() < capacity {
        heap.push(hit);
    } else if heap.peek().is_some_and(|last| hit < *last) {
        *heap.peek_mut().unwrap() = hit;
    }
}

impl Catalog {
    pub fn find(
        &mut self,
        input: &str,
        filter: Filter,
        pinned: &HashSet<PathBuf>,
        page: usize,
    ) -> Matches {
        self.find_ranked(input, filter, pinned, page, None)
    }

    pub fn find_ranked(
        &mut self,
        input: &str,
        filter: Filter,
        pinned: &HashSet<PathBuf>,
        page: usize,
        boost: Option<&Boost<'_>>,
    ) -> Matches {
        let query = match Query::parse(input) {
            Ok(query) => query,
            Err(message) => {
                return Matches {
                    entries: Vec::new(),
                    counts: [0; 4],
                    mode: pattern::split(input).1,
                    error: Some(message),
                };
            }
        };
        let found =
            self.collect_matches(&query, input.trim().is_empty(), filter, pinned, page, boost);
        if found.counts == [0; 4]
            && matches!(
                filter,
                Filter::All | Filter::Type(Kind::App) | Filter::Pinned
            )
            && let Some(suffix) = input.trim().strip_prefix('*')
            && (4..=64).contains(&suffix.chars().count())
            && suffix.chars().all(char::is_alphanumeric)
        {
            let suggestion = Query {
                near_suffix: Some(suffix.to_lowercase()),
                ..Query::default()
            };
            let similar = self.collect_matches(&suggestion, false, filter, pinned, page, boost);
            if similar.counts != [0; 4] {
                return similar;
            }
        }
        found
    }
    fn collect_matches(
        &mut self,
        query: &Query,
        homepage: bool,
        filter: Filter,
        pinned: &HashSet<PathBuf>,
        page: usize,
        boost: Option<&Boost<'_>>,
    ) -> Matches {
        let mode = query.mode();
        let mut groups = std::array::from_fn::<_, 4, _>(|_| BinaryHeap::new());
        let mut counts = [0; 4];
        let mut apps = applications::Applications::default();
        let group_apps = !query.path
            && query.extensions.is_empty()
            && query.folders.is_none()
            && !query.explicit_executable;
        let capacity = (page + 1) * PAGE_SIZE;
        let offset = page * PAGE_SIZE;
        let pinned_names: HashSet<_> = pinned.iter().filter_map(|p| p.file_name()).collect();
        let home = self.home.as_ref().filter(|_| homepage);
        let mut candidates: HashSet<&Path> = HashSet::new();
        let targeted = home.is_some() || filter == Filter::Pinned;
        if targeted {
            if let Some(home) = home {
                candidates.extend(home.keys().map(PathBuf::as_path));
            }
            candidates.extend(pinned.iter().filter_map(|p| p.parent()));
        }
        let mut scratch = String::new();
        let mut visit = |folder: DirectoryView<'_>| {
            let resolved = std::cell::OnceCell::new();
            let dir = || resolved.get_or_init(|| folder.path.resolve()).as_ref();
            let source = home.and_then(|h| h.get(dir())).copied();
            let parent = if query.path {
                let path = dir().to_string_lossy().replace('\\', "/");
                if query.regex.is_some() {
                    path
                } else {
                    path.to_lowercase()
                }
            } else {
                String::new()
            };
            let mut parent = parent;
            if query.path && !parent.ends_with('/') {
                parent.push('/');
            }
            let mut full = parent.clone();
            for (idx, record) in folder.records.iter().enumerate() {
                if (query.near_suffix.is_some() && record.kind != Kind::App)
                    || matches!(filter,Filter::Type(kind) if kind!=record.kind)
                {
                    continue;
                }
                let key = record.key.text(&mut scratch);
                let Some(rank) = query.rank(&parent, &mut full, &record, key) else {
                    continue;
                };
                let fixed = !pinned.is_empty()
                    && pinned_names.contains(record.file)
                    && pinned.contains(&dir().join(record.file));
                if filter == Filter::Pinned && !fixed {
                    continue;
                }
                if home.is_some() && !fixed {
                    if source.is_none()
                        || record.hidden
                        || key.starts_with(['.', '$', '~'])
                        || key.ends_with(".tmp")
                        || key.ends_with(".part")
                        || key.ends_with(".crdownload")
                    {
                        continue;
                    }
                    if record.kind == Kind::App {
                        if !key.ends_with(".lnk")
                            || key.contains("uninstall")
                            || key.contains("卸载")
                        {
                            continue;
                        }
                    } else if source == Some(true) {
                        continue;
                    }
                }
                let group = if !matches!(filter, Filter::Type(_)) && fixed {
                    0
                } else {
                    record.kind.group()
                };

                let recent = if home.is_some() { record.modified } else { 0 };
                let link = key.ends_with(".lnk");
                // Rank before truncation. Pins and exact matches stay ahead of
                // all weaker matches even at the maximum learned weight.
                let bonus = boost.map_or(0, |score| score(dir(), record.file).min(500));
                let cost = if rank == 0 {
                    500
                } else {
                    1000 + 250 * u16::from(rank - 1)
                };
                let priority = (!fixed, cost - bonus, rank, link, std::cmp::Reverse(recent));
                let own = || Hit {
                    priority,
                    key: key.into(),
                    dir: dir().to_owned(),
                    record: Record {
                        file: record.file.to_owned(),
                        key: (),
                        kind: record.kind,
                        bytes: record.bytes,
                        hidden: record.hidden,
                        descend: record.descend,
                        traversal_only: record.traversal_only,
                        modified: record.modified,
                    },
                };
                if group_apps && record.kind == Kind::App {
                    if key.ends_with(".exe") {
                        apps.add(&dir().join(record.file), group, own());
                        continue;
                    }
                    if link && let Ok(i) = folder.links.binary_search_by_key(&idx, |v| v.0) {
                        apps.add(&folder.links[i].1, group, own());
                        continue;
                    }
                }
                counts[group] += 1;
                let heap: &mut BinaryHeap<Hit> = &mut groups[group];
                if heap.len() == capacity
                    && let Some(last) = heap.peek()
                {
                    let order = priority
                        .cmp(&last.priority)
                        .then_with(|| key.cmp(&last.key))
                        .then_with(|| dir().cmp(&last.dir));
                    if order.is_gt() {
                        continue;
                    }
                }
                offer(heap, capacity, own());
            }
        };
        if targeted {
            for path in candidates {
                if let Some(folder) = self.dirs.get(path) {
                    visit(folder);
                }
            }
        } else {
            for d in &self.dirs.live {
                visit(d.view());
            }
            #[cfg(any(feature = "native-index", test))]
            for s in &mut self.dirs.snapshots {
                s.scan(query, filter, &mut visit);
            }
        }
        for (group, hit) in apps.results() {
            counts[group] += 1;
            offer(&mut groups[group], capacity, hit);
        }
        let mut entries = Vec::new();
        for (heap, limit) in groups.into_iter().zip(overview_limits(counts)) {
            for hit in heap.into_sorted_vec().into_iter().skip(offset).take(limit) {
                entries.push(hit.record.visible(&hit.dir));
            }
        }
        Matches {
            entries,
            counts,
            mode,
            error: None,
        }
    }
}

pub const PAGE_SIZE: usize = 40;

#[cfg(any(test, feature = "visual-test"))]
impl Catalog {
    pub fn from_entries(entries: &[Entry]) -> Self {
        let mut c = Self::default();
        for e in entries {
            let path = e.path.parent().unwrap();
            let mut dir = c.dirs.take(path).unwrap_or_else(|| Directory::new(path, 0));
            dir.records
                .push(Record::new(e.path.file_name().unwrap().into(), e.kind));
            c.dirs.live.insert(dir);
        }
        c
    }
}
impl Kind {
    pub fn group(self) -> usize {
        match self {
            Self::App => 1,
            Self::File => 2,
            Self::Folder => 3,
        }
    }
}

// Keep every matching type on screen. Lend unused rows to other groups.
pub fn overview_limits(counts: [usize; 4]) -> [usize; 4] {
    if counts.iter().filter(|&&n| n > 0).count() <= 1 {
        return counts.map(|n| n.min(PAGE_SIZE));
    }
    let budget = if counts[0] > 0 { 5 } else { 6 };
    let desired = if counts[0] > 0 {
        [1, 2, 1, 1]
    } else {
        [0, 3, 2, 1]
    };
    let mut limits = std::array::from_fn(|i| counts[i].min(desired[i]));
    while limits.iter().sum::<usize>() < budget {
        let Some(i) = (0..4)
            .filter(|&i| limits[i] < counts[i])
            .min_by_key(|&i| limits[i])
        else {
            break;
        };
        limits[i] += 1;
    }
    limits
}
pub use possu_platform::time::stamp;

impl Entry {
    pub fn size_label(&self) -> String {
        if self.kind == Kind::Folder || self.is_shortcut() {
            "计算中…".into()
        } else {
            possu_files::size_label(self.bytes)
        }
    }
    pub fn metadata(&self) -> String {
        format!("{} · {}", self.size_label(), self.modified)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn find(entries: &[Entry], query: &str, filter: Option<Kind>) -> Vec<usize> {
        Catalog::from_entries(entries)
            .find(
                query,
                filter.map_or(Filter::All, Filter::Type),
                &Default::default(),
                0,
            )
            .entries
            .iter()
            .map(|e| entries.iter().position(|i| i.path == e.path).unwrap())
            .collect()
    }
    fn scan(roots: Vec<(PathBuf, bool)>, rules: &[String]) -> Vec<Entry> {
        let mut c = Catalog::new(roots, rules.to_vec());
        while c.scanning() {
            c.step();
        }
        assert_eq!(
            c.counts().values().sum::<usize>(),
            c.dirs.iter().map(|d| d.records.len()).sum::<usize>()
        );
        c.find("", Filter::All, &Default::default(), 0).entries
    }
    #[test]
    fn homepage_keeps_system_files_searchable() {
        let items = [
            ("Windows/WinSxS/$$.cdf-ms", Kind::File),
            ("Windows/Installer/$PatchCache$", Kind::Folder),
            ("Menu/Tools/Editor.lnk", Kind::App),
            ("Desktop/report.txt", Kind::File),
            ("Desktop/Work", Kind::Folder),
            ("Desktop/setup.exe", Kind::App),
            ("Desktop/~$report.docx", Kind::File),
            ("Menu/Tools/manual.txt", Kind::File),
            ("Desktop/old.txt", Kind::File),
        ]
        .map(|(p, k)| Entry::new(p.into(), k));
        let mut c = Catalog::from_entries(&items);
        let mut menu = Directory::new(Path::new("Menu"), 0);
        menu.records.push(Record {
            descend: true,
            traversal_only: true,
            ..Record::new("Tools".into(), Kind::Folder)
        });
        c.dirs.live.insert(menu);
        c.set_home(vec![("Menu".into(), true), ("Desktop".into(), false)]);
        let mut desktop = c.dirs.take(Path::new("Desktop")).unwrap();
        let mut records = packed::Records::new(desktop.records.path());
        for view in desktop.records.iter() {
            let mut r = Record::new(view.file.to_owned(), view.kind);
            if view.file == "report.txt" {
                r.modified = 10;
            }
            records.push(r);
        }
        desktop.records = records;
        c.dirs.live.replace(desktop);
        let empty = HashSet::new();
        let hits = c.find("", Filter::All, &empty, 0);
        assert_eq!(hits.counts, [0, 1, 2, 1]);
        assert_eq!(hits.entries[1].name, "report.txt");
        assert_eq!(c.find("cdf-ms", Filter::All, &empty, 0).entries.len(), 1);
        assert_eq!(c.find("setup", Filter::All, &empty, 0).entries.len(), 1);
        assert_eq!(
            c.find(
                "",
                Filter::All,
                &[items[1].path.clone()].into_iter().collect(),
                0
            )
            .counts,
            [1, 1, 2, 1]
        );
    }
    #[test]
    fn collapse_only_matching_app_targets() {
        let items = [
            "C:/Apps/kiri.exe",
            "C:/Menu/Kiri.lnk",
            "D:/Other/kiri.exe",
            "C:/Menu/Alternate.lnk",
        ]
        .map(|p| Entry::new(p.into(), Kind::App));
        let mut c = Catalog::from_entries(&items);
        let mut menu = c.dirs.take(Path::new("C:/Menu")).unwrap();
        menu.links = Some(Box::new(Links(vec![
            (0, "C:/Apps/KIRI.exe".into()),
            (1, items[0].path.clone()),
        ])));
        c.dirs.live.replace(menu);
        let found = c.find("kiri", Filter::All, &Default::default(), 0);
        assert_eq!(found.counts, [0, 2, 0, 0]);
        assert!(
            found
                .entries
                .iter()
                .all(|e| e.path.extension().unwrap() == "exe")
        );
        assert_eq!(
            c.find("alternate", Filter::All, &Default::default(), 0)
                .entries[0]
                .path,
            items[3].path
        );
        let pinned = [items[1].path.clone()].into_iter().collect();
        let found = c.find("kiri", Filter::All, &pinned, 0);
        assert_eq!(found.counts, [1, 1, 0, 0]);
        assert_eq!(found.entries[0].path, items[1].path);
    }
    #[test]
    fn edge_updates_share_the_stable_launcher_only_for_app_searches() {
        let items = [
            "C:/Microsoft/EdgeCore/Optimized/msedge.exe",
            "C:/Microsoft/Edge/Application/159.0.4402.72/msedge.exe",
            "C:/Microsoft/EdgeCore/159.0.4402.72/msedge.exe",
            "C:/Microsoft/Edge/Application/159.0.4402.78/msedge.exe",
            "C:/Microsoft/EdgeCore/159.0.4402.78/msedge.exe",
            "C:/Microsoft/Edge/Application/msedge.exe",
        ]
        .map(|p| Entry::new(p.into(), Kind::App));
        let mut c = Catalog::from_entries(&items);
        c.compact_index();
        for q in [
            "m*edge",
            "M*EDGE",
            "msedge",
            "edge",
            "glob:m?edge",
            "re:msedge$",
            "*eege",
        ] {
            for filter in [Filter::All, Filter::Type(Kind::App)] {
                let found = c.find(q, filter, &Default::default(), 0);
                assert_eq!(found.counts, [0, 1, 0, 0], "{q}");
                assert_eq!(found.entries[0].path, items[5].path);
            }
        }
        let pins = HashSet::from([items[0].path.clone()]);
        let pinned = c.find("m*edge", Filter::All, &pins, 0);
        assert_eq!(pinned.counts, [1, 0, 0, 0]);
        assert_eq!(pinned.entries[0].path, items[0].path);
        for q in [
            "msedge.exe",
            "glob:*.EXE",
            "ext:exe m*edge",
            "C:/Microsoft/",
        ] {
            assert_eq!(
                c.find(q, Filter::All, &Default::default(), 0).counts[1],
                6,
                "{q}"
            );
        }
        let mut separate = Vec::from(items);
        for p in [
            "D:/Microsoft/Edge/Application/msedge.exe",
            "C:/Microsoft/Edge Beta/Application/msedge.exe",
            "C:/Microsoft/EdgeCore/Work/msedge.exe",
            "C:/Portable/msedge.exe",
        ] {
            separate.push(Entry::new(p.into(), Kind::App));
        }
        let mut c = Catalog::from_entries(&separate);
        assert_eq!(
            c.find("m*edge", Filter::All, &Default::default(), 0).counts[1],
            5
        );
    }

    #[test]
    fn gui_and_command_entry_share_a_result() {
        let items = [
            "C:/Kiri/bin/kiri.exe",
            "C:/Kiri/kiri-win.exe",
            "C:/Menu/Kiri.lnk",
            "C:/Kiri/bin/kiri-forge.exe",
            "D:/Other/Kiri.exe",
        ]
        .map(|p| Entry::new(p.into(), Kind::App));
        let mut c = Catalog::from_entries(&items);
        let mut menu = c.dirs.take(Path::new("C:/Menu")).unwrap();
        menu.add_link((0, items[1].path.clone()));
        c.dirs.live.replace(menu);
        let found = c.find("kiri", Filter::All, &Default::default(), 0);
        assert_eq!(found.counts, [0, 3, 0, 0]);
        assert!(found.entries.iter().any(|r| r.path == items[2].path));
        assert_eq!(
            c.find("kiri.exe", Filter::All, &Default::default(), 0)
                .counts[1],
            2
        );
        assert_eq!(
            c.find("C:/Kiri/bin/", Filter::All, &Default::default(), 0)
                .counts[1],
            2
        );
    }
    #[test]
    fn syntax() {
        let items = [
            Entry::new("D:/Work/Annual Report.PDF".into(), Kind::File),
            Entry::new("D:/Work/Report".into(), Kind::Folder),
        ];
        for q in [
            r"D:\Work\ annual",
            "report annual",
            "*.pdf",
            "ext:doc;pdf",
            "file:report",
            r#""Annual Report""#,
        ] {
            assert_eq!(find(&items, q, None), [0], "{q}");
        }
        assert_eq!(find(&items, "folder:report", None), [1]);
        assert!(find(&items, "C:/Work/", None).is_empty());
    }
    #[test]
    fn regex_and_glob_search() {
        let items = [
            ("D:/Work/Report 2026.PDF", Kind::File),
            ("D:/Work/report 2025.txt", Kind::File),
            ("D:/Work/项目甲", Kind::Folder),
            ("D:/Work/项目乙丙", Kind::Folder),
            ("D:/Work/[draft]+(1).rs", Kind::File),
            ("D:/Work/😀.rs", Kind::File),
            ("D:/Work/Report 2026.PDF.bak", Kind::File),
        ]
        .map(|(path, kind)| Entry::new(path.into(), kind));
        for (q, expected) in [
            (r"regex:^Report\s\d{4}\.pdf$", &[0][..]),
            (r"re:(?-i)^report \d+\.txt$", &[1]),
            (r"ext:pdf;txt file:re:^report 202[56]", &[0, 1]),
            (r"folder:regex:^项目.$", &[2]),
            (r"RE:^D:/Work/Report 2026\.pdf$", &[0]),
            (r"regex:^(?-i)REPORT", &[]),
            (r"glob:Report ????.pdf", &[0]),
            (r"glob:[draft]+(?).rs", &[4]),
            (r"glob:report", &[]),
            (r"folder:项目?", &[2]),
            (r"项目?*", &[2, 3]),
            (r"file:?.rs", &[5]),
            (r"ext:rs ?.*", &[5]),
            (r"D:\Work\项目?", &[2]),
            (r"*.PDF", &[0]),
        ] {
            let mut got = find(&items, q, None);
            got.sort_unstable();
            assert_eq!(got, expected, "{q}");
        }
    }

    #[test]
    fn edge_shortcuts_and_exe_are_searchable_by_display_suffix() {
        let items = [
            Entry::new("Menu/Microsoft Edge.lnk".into(), Kind::App),
            Entry::new("Apps/msedge.exe".into(), Kind::App),
            Entry::new("D:/knowledge.txt".into(), Kind::File),
        ];
        for q in ["*dge", "*eege", "glob:*dge", "*d?e", r"re:edge$"] {
            let mut got = find(&items, q, None);
            got.sort_unstable();
            assert_eq!(got, [0, 1], "{q}");
        }
        assert_eq!(find(&items, "*.exe", None), [1]);
        assert_eq!(find(&items, "*.lnk", None), [0]);
        assert!(find(&items, "glob:*eege", None).is_empty());
        assert!(find(&items, "*eege", Some(Kind::File)).is_empty());
        let mut c = Catalog::from_entries(&items);
        c.compact_index();
        let pins = HashSet::from([items[0].path.clone()]);
        let result = c.find("*eege", Filter::Pinned, &pins, 0);
        assert_eq!(result.mode, SearchMode::SimilarApp);
        assert_eq!(result.counts, [1, 0, 0, 0]);
        assert_eq!(result.entries[0].path, items[0].path);
        let exact = [
            Entry::new("Menu/eege.exe".into(), Kind::App),
            Entry::new("Apps/msedge.exe".into(), Kind::App),
        ];
        assert_eq!(find(&exact, "*eege", None), [0]);
    }

    #[test]
    fn invalid_patterns_cannot_accidentally_match_everything() {
        let mut c = Catalog::from_entries(&[Entry::new("Menu/Edge.lnk".into(), Kind::App)]);
        for q in [
            "regex:",
            "re:(",
            "regex:[abc",
            "glob: ",
            "regex:(a{1000}){1000}",
        ] {
            let result = c.find(q, Filter::All, &Default::default(), 0);
            assert!(result.error.is_some(), "{q}");
            assert!(result.entries.is_empty());
        }
        assert_eq!(
            c.find("re:Edge", Filter::All, &Default::default(), 0)
                .entries
                .len(),
            1
        );
    }

    #[test]
    fn exclusion_patterns() {
        assert!(wildcard("*.tmp", "notes.tmp"));
        assert!(wildcard("*/build/*/cache", "c:/work/build/debug/cache"));
        assert!(wildcard("a**z", "az"));
        assert!(!wildcard("*.tmp", "notes.tmp.txt"));
        assert!(!wildcard("abc*bc", "abc"));
        assert!(!wildcard(".git", ".github"));
    }

    #[test]
    fn personalization_precedes_pagination_but_respects_pins_and_exact_matches() {
        let mut items = (0..80)
            .map(|i| Entry::new(format!("demo/code{i:02}").into(), Kind::File))
            .collect::<Vec<_>>();
        items.push(Entry::new("demo/code".into(), Kind::File));
        let mut c = Catalog::from_entries(&items);
        let pinned = HashSet::from([items[5].path.clone()]);
        let score = |_: &Path, name: &std::ffi::OsStr| if name == "code79" { 500 } else { 0 };
        let find = |c: &mut Catalog, page| {
            c.find_ranked(
                "code",
                Filter::Type(Kind::File),
                &pinned,
                page,
                Some(&score),
            )
            .entries
        };
        let first = find(&mut c, 0);
        assert_eq!(first[0].path, items[5].path);
        assert_eq!(first[1].path, items[80].path);
        assert_eq!(first[2].path, items[79].path);
        assert!(!find(&mut c, 1).iter().any(|e| e.path == items[79].path));
    }

    #[test]
    fn ranking() {
        let items = [
            "MyCode.txt",
            "Code.lnk",
            "CloudEditor.exe",
            "Codebook",
            "中文笔记.md",
        ]
        .map(|p| {
            Entry::new(
                p.into(),
                if p.ends_with("lnk") || p.ends_with("exe") {
                    Kind::App
                } else {
                    Kind::File
                },
            )
        });
        assert_eq!(find(&items, " CODE ", None), [1, 2, 3, 0]);
        assert_eq!(find(&items, "中记", None), [4]);
        assert!(find(&items, r#""中记""#, None).is_empty());
        assert_eq!(find(&items, "", None), [2, 1, 3, 0, 4]);
        assert_eq!(items[1].name, "Code");
    }
    #[test]
    fn fast_ascii_ranking_matches_general_ranker() {
        for name in [
            "a",
            "aaab",
            "aaa.b.exe",
            "éAAb.txt",
            "ab.exe",
            "文档.a.b",
            "a__b__ab",
            "xabc",
            "a.b",
            "Z.BAT",
        ] {
            for kind in [Kind::File, Kind::App] {
                let mut records = packed::Records::default();
                records.push(Record::new(name.into(), kind));
                let r = records.iter().next().unwrap();
                let key = name.to_lowercase();
                for term in [
                    "*", "a", "aa", "aba", "ab", "aab", "a.b", "a.b.", "abc", "z", "bat", ".",
                ] {
                    let mut q = Query::parse(term).unwrap();
                    let fast = q.rank("", &mut String::new(), &r, &key);
                    q.all_names = false;
                    q.simple_ascii = false;
                    assert_eq!(
                        fast,
                        q.rank("", &mut String::new(), &r, &key),
                        "{name} {term}"
                    );
                }
            }
        }
    }
    #[test]
    fn grouped_overview() {
        assert_eq!(overview_limits([0, 50, 50, 50]), [0, 3, 2, 1]);
        assert_eq!(overview_limits([0, 0, 50, 50]), [0, 0, 3, 3]);
        assert_eq!(overview_limits([1, 50, 50, 50]), [1, 2, 1, 1]);
        assert_eq!(overview_limits([0, 0, 0, 80]), [0, 0, 0, 40]);
    }

    #[test]
    fn filter_before_limit() {
        let mut items: Vec<_> = (0..45)
            .map(|i| Entry::new(format!("note{i}.exe").into(), Kind::App))
            .collect();
        items.push(Entry::new("notes".into(), Kind::Folder));
        items.push(Entry::new("note.txt".into(), Kind::File));
        let pinned = [items[46].path.clone()].into_iter().collect();
        let mut c = Catalog::from_entries(&items);
        assert_eq!(
            c.find("note", Filter::Type(Kind::App), &pinned, 1)
                .entries
                .len(),
            5
        );
        assert_eq!(
            c.find("", Filter::Pinned, &pinned, 0).entries[0].path,
            items[46].path
        );
        for query in ["note", ""] {
            assert_eq!(
                c.find(query, Filter::All, &pinned, 0).entries[0].path,
                items[46].path
            );
            let matches = c.find(query, Filter::All, &Default::default(), 0);
            assert_eq!(matches.counts, [0, 45, 1, 1]);
            assert_eq!(matches.entries.len(), 6);
            assert_eq!(matches.entries[4].path, items[46].path);
            assert_eq!(matches.entries[5].path, items[45].path);
        }
        assert_eq!(find(&items, "note", Some(Kind::App)).len(), 40);
        assert_eq!(find(&items, "note", Some(Kind::File)), [46]);
        assert_eq!(find(&items, "", Some(Kind::Folder)), [45]);
        assert!(find(&items, "txt", Some(Kind::App)).is_empty());
    }

    #[test]
    fn home_scan_only_recurses_into_menus() {
        let base = std::env::temp_dir().join(format!("possu-home-{}", std::process::id()));
        for sub in ["Menu/Tools", "Docs/deep", "skip/Docs", "Other"] {
            fs::create_dir_all(base.join(sub)).unwrap();
        }
        fs::write(base.join("Docs/visible.txt"), []).unwrap();
        fs::write(base.join("Menu/Tools/app.exe"), []).unwrap();
        let mut c = Catalog::new(vec![(base.clone(), false)], vec!["skip/".into()]);
        let folders = [
            (base.join("Menu"), true),
            (base.join("Docs"), false),
            (base.join("skip/Docs"), false),
            (base.with_extension("disabled"), false),
        ];
        assert_eq!(c.limit_to_home(&folders), folders[..2]);
        while c.scanning() {
            c.step();
        }
        assert_eq!(c.dirs.iter().count(), 3);
        assert!(c.dirs.contains(base.join("Menu/Tools").as_path()));
        assert!(!c.dirs.contains(base.join("Docs/deep").as_path()));
        assert_eq!(c.find("", Filter::All, &Default::default(), 0).counts[2], 1);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn watch_updates_respect_rules_and_roots() {
        let dir = std::env::temp_dir().join(format!("possu-watch-{}", std::process::id()));
        fs::create_dir_all(dir.join("skip")).unwrap();
        let paths = ["a.txt", "skip/b.md", "app.exe", "removed"].map(|p| dir.join(p));
        for p in &paths[..3] {
            fs::write(p, []).unwrap();
        }
        let mut c = Catalog::new(vec![(dir.clone(), false)], vec!["skip/".into()]);
        c.step();
        assert_eq!(c.counts()[&dir], 2);
        fs::rename(dir.join("skip"), dir.join("added")).unwrap();
        fs::remove_file(&paths[0]).unwrap();
        assert!(c.changed(paths.to_vec()));
        while c.scanning() {
            c.step();
        }
        assert_eq!(c.counts()[&dir], 3);
        fs::remove_dir_all(dir.join("added")).unwrap();
        c.changed(paths.to_vec());
        assert_eq!(c.counts()[&dir], 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shortcut_filters_use_indexed_kind_before_and_after_compaction() {
        let entries = [
            Entry::new("Recent/Possu.lnk".into(), Kind::Folder),
            Entry::new("Recent/Possu-ABC.html.lnk".into(), Kind::File),
            Entry::new("Menu/Possu.lnk".into(), Kind::App),
        ];
        let mut c = Catalog::from_entries(&entries);
        for n in 0..1024 {
            c.dirs
                .live
                .insert(Directory::new(Path::new(&format!("Other/{n}")), 0));
        }
        for _ in 0..2 {
            for item in &entries {
                let found = c.find("Possu", Filter::Type(item.kind), &HashSet::new(), 0);
                assert_eq!(found.entries.len(), 1);
                assert_eq!(found.entries[0].path, item.path);
            }
            assert_eq!(
                c.find("*.lnk", Filter::All, &HashSet::new(), 0).counts,
                [0, 1, 1, 1]
            );
            c.compact_index();
            assert!(!c.dirs.snapshots.is_empty());
        }
    }

    #[test]
    fn application_extensions_only_apply_to_files() {
        for ext in ["exe", "lnk", "url"] {
            let name = format!("Possu.{ext}");
            assert_eq!(classify(name.as_ref(), false), Kind::App);
            assert_eq!(classify(name.as_ref(), true), Kind::Folder);
        }
        assert_eq!(classify("notes.txt".as_ref(), false), Kind::File);
    }

    #[test]
    fn nested_and_overlapping_roots() {
        let dir = std::env::temp_dir().join(format!("possu-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/test.LNK"), []).unwrap();
        fs::write(dir.join("sub/note.txt"), "本地  预览").unwrap();
        assert_eq!(scan(vec![(dir.clone(), true)], &[]).len(), 1);
        assert_eq!(
            scan(vec![(dir.clone(), false), (dir.join("sub"), false)], &[]).len(),
            3
        );
        assert!(scan(vec![(dir.clone(), false)], &["sub/".into()]).is_empty());
        assert_eq!(scan(vec![(dir.clone(), false)], &["*.lnk".into()]).len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
