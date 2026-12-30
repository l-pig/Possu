//! Directory navigation reuses the preview actions without changing the global search.
use super::*;
use possu_search::browse::Listing;
use std::{mem, sync::Arc};

struct Origin {
    query: String,
    selected: usize,
    entries: Vec<Entry>,
    hits: Vec<usize>,
    matches: [usize; 4],
    smart: Vec<possu_plugins::smart::Suggestion>,
    mode: SearchMode,
    preview: bool,
}
struct Location {
    path: PathBuf,
    filter: String,
    selected: Option<PathBuf>,
}
pub(super) struct Browser {
    origin: Origin,
    parents: Vec<Location>,
    pub listing: Listing,
    rows: Vec<usize>,
    pub offset: usize,
    pub expanded: bool,
}
impl Browser {
    pub fn total(&self) -> usize {
        self.rows.len()
    }
}
impl Launcher {
    pub(super) fn enter_dir(&mut self, tx: &mut Tx) {
        let Some(&i) = self.selected_hit() else {
            return;
        };
        if self.entries[i].kind != Kind::Folder || self.hits.is_empty() {
            return;
        }
        self.load_dir(self.entries[i].path.clone(), true, tx);
    }
    pub(super) fn parent_dir(&mut self, tx: &mut Tx) {
        let Some(b) = &self.browser else { return };
        if let Some(last) = b.parents.last() {
            self.load_dir(last.path.clone(), false, tx);
        } else if let Some(path) = b.listing.folder.path.parent() {
            self.load_dir(path.to_owned(), false, tx);
        } else {
            self.exit_dir(tx);
        }
    }
    pub(super) fn load_dir(&mut self, path: PathBuf, down: bool, tx: &mut Tx) {
        let token = Arc::new(());
        let job = Arc::downgrade(&token);
        self.dir_job = Some(token);
        self.notice = "正在读取目录…";
        tx.focus("search", false);
        let handle = self.handle.clone();
        thread::spawn(move || {
            let path = if down
                && path
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("lnk"))
                && !path.is_dir()
            {
                possu_files::links::preview_target(&path).unwrap_or(path)
            } else {
                path
            };
            let result = Listing::read(&path, || job.strong_count() == 0);
            handle.update(move |s, tx| {
                if job.strong_count() == 0 {
                    return;
                }
                s.dir_job = None;
                let Ok(listing) = result else {
                    s.notice = "无法读取该目录";
                    return;
                };
                s.show_dir(listing, down, tx);
            });
        });
    }
    fn show_dir(&mut self, listing: Listing, down: bool, tx: &mut Tx) {
        let mut restore = None;
        if let Some(b) = &mut self.browser {
            let current = Location {
                path: b.listing.folder.path.clone(),
                filter: mem::take(&mut self.query.text),
                selected: self
                    .hits
                    .get(self.selected)
                    .map(|&i| self.entries[i].path.clone()),
            };
            if current.path == listing.folder.path {
                self.query.text = current.filter;
                restore = current.selected;
            } else if down {
                b.parents.push(current);
            } else if let Some(i) = b
                .parents
                .iter()
                .rposition(|x| x.path == listing.folder.path)
            {
                let old = b.parents.remove(i);
                b.parents.truncate(i);
                self.query.text = old.filter;
                restore = old.selected;
            } else {
                b.parents.clear();
                restore = Some(current.path);
            }
            b.listing = listing;
        } else {
            let origin = Origin {
                query: mem::take(&mut self.query.text),
                entries: mem::take(&mut self.entries),
                hits: mem::take(&mut self.hits),
                smart: mem::take(&mut self.smart),
                matches: self.matches,
                selected: self.selected,
                mode: self.search_mode,
                preview: self.preview,
            };
            self.search_mode = SearchMode::Text;
            self.browser = Some(Browser {
                origin,
                listing,
                parents: vec![],
                expanded: true,
                rows: vec![],
                offset: 0,
            });
            self.preview = true;
            self.sync_size(tx);
        }
        self.filter_dir(restore.as_deref(), tx);
    }
    pub(super) fn filter_dir(&mut self, restore: Option<&std::path::Path>, tx: &mut Tx) {
        let Some(b) = &mut self.browser else { return };
        b.rows = b.listing.filter(&self.query.text);
        self.matches = [0; 4];
        for &i in &b.rows {
            self.matches[b.listing.children[i].kind.group()] += 1;
        }
        let index = restore
            .and_then(|path| {
                b.rows
                    .iter()
                    .position(|&i| b.listing.children[i].path == path)
            })
            .unwrap_or(0);
        self.dir_page(index, tx);
    }
    pub(super) fn dir_page(&mut self, index: usize, tx: &mut Tx) {
        let Some(b) = &mut self.browser else { return };
        let index = index.min(b.total().saturating_sub(1));
        b.offset = index / PAGE_SIZE * PAGE_SIZE;
        self.selected = index - b.offset;
        self.entries = b
            .rows
            .iter()
            .skip(b.offset)
            .take(PAGE_SIZE)
            .map(|&i| b.listing.children[i].clone())
            .collect();
        self.hits = (0..self.entries.len()).collect();
        if b.listing.children.is_empty() {
            self.entries.push(b.listing.folder.clone());
        }
        if !crate::visual() {
            self.shell_icons.request(&self.entries, &self.handle);
        }
        self.update_preview();
        tx.scroll_into_view(format!("result-{}", self.selected));
        tx.focus("search", false);
    }
    pub(super) fn restore_search(&mut self) {
        self.dir_job = None;
        let Some(b) = self.browser.take() else { return };
        let o = b.origin;
        self.query.text = o.query;
        self.entries = o.entries;
        self.hits = o.hits;
        self.matches = o.matches;
        self.smart = o.smart;
        self.selected = o.selected;
        self.search_mode = o.mode;
        self.preview = o.preview;
        self.preview_job = None;
        self.preview_size = None;
        self.excerpt.clear();
    }
    pub(super) fn exit_dir(&mut self, tx: &mut Tx) {
        self.restore_search();
        self.update_preview();
        self.sync_size(tx);
        tx.focus("search", false);
        tx.scroll_into_view(format!("result-{}", self.selected));
    }
    pub(super) fn browse_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.ctrl || event.mods.alt || event.logo || event.mods.shift {
            return false;
        }
        if event.key == Key::Right
            && !tx.query_selected
            && (self.query.text.is_empty() || tx.caret.is_none_or(|c| c >= self.query.text.len()))
            && self
                .selected_hit()
                .is_some_and(|&i| self.entries[i].kind == Kind::Folder)
            && !self.hits.is_empty()
        {
            self.enter_dir(tx);
            return true;
        }
        let Some(b) = &self.browser else { return false };
        let pos = b.offset + self.selected;
        let n = b.total();
        match event.key {
            Key::Escape => self.exit_dir(tx),
            Key::Left
                if !tx.query_selected
                    && (self.query.text.is_empty() || tx.caret.unwrap_or(0) == 0) =>
            {
                self.parent_dir(tx)
            }
            Key::PageDown => self.dir_page(pos + PAGE, tx),
            Key::PageUp => self.dir_page(pos.saturating_sub(PAGE), tx),
            Key::Down if n > 0 && (self.selected + 1 == self.hits.len()) => {
                self.dir_page((pos + 1) % n, tx)
            }
            Key::Up if n > 0 && self.selected == 0 => self.dir_page((pos + n - 1) % n, tx),
            Key::Function(5) => self.load_dir(b.listing.folder.path.clone(), false, tx),
            _ => return false,
        }
        true
    }
}
