//! Own the scan queue and optional volume journals together. A root that
//! cannot be opened by a journal backend stays in the directory queue.
use super::*;

#[derive(Default)]
pub struct Index {
    catalog: Catalog,
    #[cfg(feature = "native-index")]
    volumes: ntfs::Volumes,
}

impl Index {
    pub fn directories(roots: Vec<(PathBuf, bool)>, rules: Vec<String>) -> Self {
        Self {
            catalog: Catalog::new(roots, rules),
            #[cfg(feature = "native-index")]
            volumes: ntfs::Volumes::default(),
        }
    }

    /// Enable native indexing where supported. Pass no snapshot for a rebuild.
    pub fn automatic(
        roots: Vec<(PathBuf, bool)>,
        rules: Vec<String>,
        cache: Option<&Path>,
    ) -> Self {
        let index = Self::directories(roots, rules);
        #[cfg(feature = "native-index")]
        {
            let mut index = index;
            index.volumes = ntfs::Volumes::start(&mut index.catalog);
            if let Some(base) = cache {
                index.volumes.restore(&mut index.catalog, base);
            }
            index
        }
        #[cfg(not(feature = "native-index"))]
        {
            let _ = cache;
            index
        }
    }

    pub fn scanning(&self) -> bool {
        #[cfg(feature = "native-index")]
        if self.volumes.building() {
            return true;
        }
        self.catalog.scanning()
    }

    pub fn step(&mut self) {
        #[cfg(feature = "native-index")]
        if self.volumes.building() {
            self.volumes.step(&mut self.catalog);
        } else if self.volumes.active() {
            self.volumes.scan_step(&mut self.catalog);
        } else {
            self.catalog.step();
        }
        #[cfg(not(feature = "native-index"))]
        self.catalog.step();
    }

    pub fn set_home(&mut self, folders: Vec<(PathBuf, bool)>) {
        self.catalog.set_home(folders);
    }
    pub fn limit_to_home(&mut self, folders: &[(PathBuf, bool)]) -> Vec<(PathBuf, bool)> {
        self.catalog.limit_to_home(folders)
    }
    pub fn counts(&self) -> HashMap<PathBuf, usize> {
        self.catalog.counts()
    }
    pub fn find(
        &mut self,
        input: &str,
        filter: Filter,
        pinned: &HashSet<PathBuf>,
        page: usize,
    ) -> Matches {
        self.catalog.find(input, filter, pinned, page)
    }
    pub fn find_ranked(
        &mut self,
        input: &str,
        filter: Filter,
        pinned: &HashSet<PathBuf>,
        page: usize,
        boost: Option<&Boost<'_>>,
    ) -> Matches {
        self.catalog.find_ranked(input, filter, pinned, page, boost)
    }
    pub fn changed(&mut self, paths: Vec<PathBuf>) -> bool {
        self.catalog.changed(paths)
    }

    pub fn journal_roots(&self) -> HashSet<PathBuf> {
        #[cfg(feature = "native-index")]
        {
            self.volumes.roots()
        }
        #[cfg(not(feature = "native-index"))]
        {
            HashSet::new()
        }
    }
    pub fn has_journals(&self) -> bool {
        #[cfg(feature = "native-index")]
        {
            self.volumes.active()
        }
        #[cfg(not(feature = "native-index"))]
        {
            false
        }
    }
    pub fn poll(&mut self) -> bool {
        #[cfg(feature = "native-index")]
        {
            self.volumes.poll(&mut self.catalog)
        }
        #[cfg(not(feature = "native-index"))]
        {
            false
        }
    }
}

#[cfg(feature = "native-index")]
impl Index {
    pub fn restored(&self) -> HashSet<PathBuf> {
        self.volumes.restored()
    }
    pub fn journal_only(&self) -> HashSet<PathBuf> {
        self.volumes.unprivileged()
    }
    pub fn checkpoint(&mut self, base: &Path) {
        self.volumes.checkpoint(&self.catalog, base);
    }
    pub fn can_unload(&self, base: &Path) -> bool {
        self.volumes.can_unload(self.catalog.roots.len(), base)
    }
    pub fn trim_views(&mut self) {
        self.catalog.trim_views(&mut self.volumes);
    }
    pub fn compact_index(&mut self) {
        self.catalog.compact_index();
    }
}

#[test]
fn ordinary_folders_use_portable_scan_and_track_changes() {
    let root = std::env::temp_dir().join(format!("possu-index-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let file = root.join("测试.txt");
    fs::write(&file, b"example").unwrap();
    for mut index in [
        Index::directories(vec![(root.clone(), false)], vec![]),
        Index::automatic(vec![(root.clone(), false)], vec![], None),
    ] {
        assert!(index.journal_roots().is_empty());
        while index.scanning() {
            index.step();
        }
        let find = |index: &mut Index| index.find("测试", Filter::All, &HashSet::new(), 0).entries;
        let entries = find(&mut index);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].bytes, 7);
        assert!(!entries[0].modified.is_empty());
        fs::remove_file(&file).unwrap();
        assert!(index.changed(vec![file.clone()]));
        assert!(find(&mut index).is_empty());
        fs::write(&file, b"example").unwrap();
    }
    fs::remove_file(&file).unwrap();
    fs::remove_dir(root).unwrap();
}
