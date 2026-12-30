//! Resolve launch targets before counting groups or taking a page. This runs on
//! the index worker. Only remaining name collisions need file identity checks.
use super::Hit;
use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
};
type FileId = same_file::Handle;
// Keep handles alive only for this merge. Windows may reuse IDs after close.
fn file_id(path: &Path) -> Option<FileId> {
    same_file::Handle::from_file(possu_platform::metadata::open_local(path)?).ok()
}

type Version = [u32; 6];

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Source {
    Stable,
    Current,
    Release(Reverse<Version>),
    Copy,
    Backup,
    CommandLine,
}

fn version(segment: &str) -> Option<Version> {
    let raw = segment
        .strip_prefix("app-")
        .or_else(|| segment.strip_prefix("version-"))
        .or_else(|| segment.strip_prefix("v"))
        .unwrap_or(segment);
    if !raw.contains('.') {
        return None;
    }
    let mut numbers = Version::default();
    for (i, part) in raw.split('.').enumerate() {
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *numbers.get_mut(i)? = part.parse().ok()?;
    }
    Some(numbers)
}

// Preserve the install directory, channel, executable and relative subpath.
// Only consume deployment components next to the program or its bin directory.
fn identity(path: &Path) -> (String, Source) {
    let key = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let Some((dir, file)) = key.rsplit_once('/') else {
        return (key, Source::Stable);
    };
    let Some(stem) = file.strip_suffix(".exe") else {
        return (key, Source::Stable);
    };
    let (mut root, bin) = dir.strip_suffix("/bin").map_or((dir, ""), |p| (p, "/bin"));
    let mut source = Source::Stable;
    while let Some((base, segment)) = root.rsplit_once('/') {
        if base.is_empty() || base.ends_with(':') {
            break;
        }
        let kind = match segment {
            "current" | "latest" => Source::Current,
            "optimized" => Source::Copy,
            "old" | "backup" | "previous" | "updates" | "update" => Source::Backup,
            _ => match version(segment) {
                Some(v) => Source::Release(Reverse(v)),
                None => break,
            },
        };
        source = source.max(kind);
        root = base;
        if matches!(kind, Source::Release(_) | Source::Current) {
            root = root
                .strip_suffix("/versions")
                .or_else(|| root.strip_suffix("/releases"))
                .unwrap_or(root);
        }
    }
    if !bin.is_empty() && root.rsplit('/').next() == Some(stem) {
        return (format!("{root}/{stem}-win.exe"), Source::CommandLine);
    }
    if source == Source::Stable {
        return (key, source);
    }
    (format!("{root}{bin}/{file}"), source)
}

// Some installers share a sibling ProductCore tree. Only associate its
// deployment copies with an actual matching Product launcher in this search.
fn sibling(key: &str, source: Source) -> Option<String> {
    if !matches!(source, Source::Release(_) | Source::Copy) {
        return None;
    }
    let (dir, file) = key.rsplit_once('/')?;
    let product = dir.strip_suffix("core")?.trim_end_matches(['-', '_', ' ']);
    if product.ends_with('/') || product.is_empty() {
        return None;
    }
    Some(format!("{product}/application/{file}"))
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Candidate {
    unpinned: bool,
    source: Source,
    rank: u8,
    shortcut: bool,
    taskbar: bool,
    hit: Hit,
    group: usize,
    target: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Applications {
    best: HashMap<String, Candidate>,
    siblings: Vec<(String, String)>,
}

impl Applications {
    pub fn add(&mut self, target: &Path, group: usize, hit: Hit) {
        let (key, source) = identity(target);
        let (unpinned, _, rank, shortcut, _) = hit.priority;
        let taskbar = shortcut && hit.dir.ends_with("User Pinned/TaskBar");
        let item = Candidate {
            unpinned,
            source,
            rank,
            shortcut,
            taskbar,
            hit,
            group,
            target: shortcut.then(|| target.to_owned()),
        };
        if let Some(other) = sibling(&key, source) {
            self.siblings.push((key.clone(), other));
        }
        self.offer(key, item);
    }
    fn offer(&mut self, key: String, item: Candidate) {
        use std::collections::hash_map::Entry;
        match self.best.entry(key) {
            Entry::Occupied(mut slot) => {
                if item < *slot.get() {
                    slot.insert(item);
                }
            }
            Entry::Vacant(slot) => {
                slot.insert(item);
            }
        }
    }
    pub fn results(mut self) -> impl Iterator<Item = (usize, Hit)> {
        for (copy, launcher) in std::mem::take(&mut self.siblings) {
            if self
                .best
                .get(&copy)
                .is_some_and(|c| matches!(c.source, Source::Copy | Source::Release(_)))
                && self.best.contains_key(&launcher)
                && let Some(mut item) = self.best.remove(&copy)
            {
                item.source = Source::Copy;
                self.offer(launcher, item);
            }
        }
        // Different filenames can deliberately select different behavior, even
        // for the same binary. File size or a matching basename alone never suffices.
        if self.best.len() < 2 {
            return self
                .best
                .into_values()
                .map(|c| (c.group, c.hit))
                .collect::<Vec<_>>()
                .into_iter();
        }
        let mut names = HashMap::<String, usize>::new();
        for key in self.best.keys() {
            *names
                .entry(key.rsplit('/').next().unwrap().into())
                .or_default() += 1;
        }
        let mut merged = HashMap::<(&str, FileId), Candidate>::new();
        let mut results = Vec::with_capacity(self.best.len());
        for (key, item) in self.best {
            let (name, count) = names
                .get_key_value(key.rsplit('/').next().unwrap())
                .unwrap();
            if *count > 1 {
                let path = item
                    .target
                    .clone()
                    .unwrap_or_else(|| item.hit.dir.join(&item.hit.record.file));
                if let Some(id) = file_id(&path) {
                    use std::collections::hash_map::Entry;
                    match merged.entry((name.as_str(), id)) {
                        Entry::Occupied(mut slot) => {
                            if item < *slot.get() {
                                slot.insert(item);
                            }
                        }
                        Entry::Vacant(slot) => {
                            slot.insert(item);
                        }
                    }
                    continue;
                }
            }
            results.push((item.group, item.hit));
        }
        results.extend(merged.into_values().map(|item| (item.group, item.hit)));
        results.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Catalog, Entry, Filter, Kind, PAGE_SIZE};
    use std::{
        collections::HashSet,
        path::{Path, PathBuf},
    };

    fn catalog(paths: &[&str]) -> Catalog {
        let entries: Vec<_> = paths
            .iter()
            .map(|p| Entry::new((*p).into(), Kind::App))
            .collect();
        Catalog::from_entries(&entries)
    }
    #[test]
    fn deployment_layouts_preserve_channels_and_install_roots() {
        let mut c = catalog(&[
            "C:/Vendor/Sketch/Sketch.exe",
            "C:/Vendor/Sketch/app-2.1.0/Sketch.exe",
            "C:/Vendor/Sketch/versions/2.9/Sketch.exe",
            "C:/Vendor/Sketch/backup/Sketch.exe",
            "C:/Vendor/Sketch Beta/Sketch.exe",
            "D:/Portable/Sketch.exe",
            "D:/Other/Sketch.exe",
            "C:/Vendor/Sketch/Profiles/Work/Sketch.exe",
        ]);
        for q in ["sketch", "s*h", "glob:sk?tch", "re:^sketch$"] {
            let found = c.find(q, Filter::All, &Default::default(), 0);
            assert_eq!(found.counts, [0, 5, 0, 0], "{q}");
            assert!(
                found
                    .entries
                    .iter()
                    .any(|e| e.path == Path::new("C:/Vendor/Sketch/Sketch.exe"))
            );
        }
        for q in [
            "ext:exe sketch",
            "glob:sketch.exe",
            "file:sketch",
            "sketch.exe",
            "*.exe",
        ] {
            assert_eq!(
                c.find(q, Filter::All, &Default::default(), 0).counts[1],
                8,
                "{q}"
            )
        }
    }
    #[test]
    fn newest_numeric_release_wins_without_stable_launcher() {
        let mut c = catalog(&[
            "Apps/Design/releases/v1.9.1/bin/draw.exe",
            "Apps/Design/releases/v1.10.0/bin/draw.exe",
            "Apps/Design/old/bin/draw.exe",
        ]);
        let m = c.find("draw", Filter::All, &Default::default(), 0);
        assert_eq!(m.counts[1], 1);
        assert_eq!(
            m.entries[0].path,
            Path::new("Apps/Design/releases/v1.10.0/bin/draw.exe")
        );
    }
    #[test]
    fn shortcut_targets_collapse_before_pagination_and_after_compaction() {
        let mut entries = Vec::new();
        for n in 0..PAGE_SIZE + 3 {
            for dir in ["current", "app-1.10.5", "app-1.9.8"] {
                entries.push(Entry::new(
                    format!("Apps/Tool{n}/{dir}/tool{n}.exe").into(),
                    Kind::App,
                ));
            }
        }
        entries.push(Entry::new("Menu/Tool0.lnk".into(), Kind::App));
        entries.push(Entry::new("Desktop/Tool0.lnk".into(), Kind::App));
        let mut c = Catalog::from_entries(&entries);
        for dir in ["Menu", "Desktop"] {
            let mut folder = c.dirs.take(Path::new(dir)).unwrap();
            folder.add_link((0, "Apps/Tool0/app-1.9.8/tool0.exe".into()));
            c.dirs.live.replace(folder);
        }
        let pinned = HashSet::from([PathBuf::from("Menu/Tool0.lnk")]);
        for _ in 0..2 {
            let mut paths = HashSet::new();
            for page in 0..=1 {
                let found = c.find("t*ol*", Filter::Type(Kind::App), &pinned, page);
                assert_eq!(found.counts, [0, PAGE_SIZE + 3, 0, 0]);
                for e in found.entries {
                    assert!(paths.insert(e.path));
                }
            }
            assert_eq!(paths.len(), PAGE_SIZE + 3);
            assert!(paths.contains(Path::new("Menu/Tool0.lnk")));
            let exact = c.find("tool0.lnk", Filter::All, &pinned, 0);
            assert_eq!(exact.counts, [1, 1, 0, 0]);
            c.compact_index();
        }
    }
    #[test]
    fn shared_runtime_requires_a_matching_launcher() {
        let mut c = catalog(&[
            "Apps/Canary/Application/view.exe",
            "Apps/CanaryCore/1.1.12/view.exe",
            "Apps/CanaryCore/Optimized/view.exe",
            "Apps/CanaryCore/Optimized/other.exe",
            "Apps/CanaryCore/Work/view.exe",
        ]);
        let m = c.find("*", Filter::All, &Default::default(), 0);
        assert_eq!(m.counts[1], 3);
        assert!(
            m.entries
                .iter()
                .any(|e| e.path == Path::new("Apps/Canary/Application/view.exe"))
        );
        assert!(m.entries.iter().any(|e| e.name == "other"));
    }
    #[test]
    fn hard_links_merge_but_same_sized_independent_files_do_not() {
        use std::fs;
        let base = std::env::temp_dir().join(format!("possu-app-links-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        for dir in ["One", "Two", "Three"] {
            fs::create_dir(base.join(dir)).unwrap();
        }
        let first = base.join("One/test.exe");
        let second = base.join("Two/test.exe");
        fs::write(&first, b"test").unwrap();
        fs::hard_link(&first, &second).unwrap();
        fs::write(base.join("Three/test.exe"), b"test").unwrap();
        fs::hard_link(&first, base.join("Two/alias.exe")).unwrap();
        let mut c = Catalog::new(vec![(base.clone(), false)], vec![]);
        while c.scanning() {
            c.step()
        }
        let pins = HashSet::from([second.clone()]);
        let result = c.find("test", Filter::All, &pins, 0);
        assert_eq!(result.counts, [1, 1, 0, 0]);
        assert_eq!(result.entries[0].path, second);
        assert_eq!(
            c.find("glob:test.exe", Filter::All, &Default::default(), 0)
                .counts[1],
            3
        );
        assert_eq!(
            c.find("*", Filter::All, &Default::default(), 0).counts[1],
            3
        );
        fs::remove_file(&second).unwrap();
        fs::write(&second, b"test").unwrap();
        assert!(c.changed(vec![second]));
        assert_eq!(
            c.find("test", Filter::All, &Default::default(), 0).counts[1],
            3
        );
        fs::remove_dir_all(base).unwrap();
    }
}
