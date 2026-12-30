//! Distinguish independent launchers that still have the same display name.
//! Only use the visible result page. Never resolve shortcuts on the UI thread.
use super::*;
use std::path::Path;

fn suffix<'a>(path: &Path, others: impl Iterator<Item = &'a Path>) -> String {
    let parent = path.parent().unwrap_or(path);
    let parts: Vec<_> = parent.components().rev().collect();
    let mut depth = 1;
    let mut include_type = false;
    for other in others {
        let Some(dir) = other.parent() else { continue };
        let shared = parts
            .iter()
            .zip(dir.components().rev())
            .take_while(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
            .count();
        if shared == parts.len() && dir.components().count() == shared {
            include_type = true;
            continue;
        }
        depth = depth.max(shared + 1);
    }
    if include_type {
        return format!(
            "{} · {}",
            parent.file_name().unwrap_or_default().to_string_lossy(),
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_uppercase()
        );
    }
    parts
        .into_iter()
        .take(depth)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<PathBuf>()
        .display()
        .to_string()
}

impl Launcher {
    fn namesakes(&self, i: usize) -> impl Iterator<Item = &Entry> {
        let item = &self.entries[i];
        self.hits
            .iter()
            .copied()
            .filter(move |&j| {
                i != j
                    && item.kind == Kind::App
                    && self.entries[j].kind == Kind::App
                    && item.name.eq_ignore_ascii_case(&self.entries[j].name)
            })
            .map(|j| &self.entries[j])
    }
    pub(super) fn conflict_label(&self, i: usize) -> Option<String> {
        let mut others = self.namesakes(i).peekable();
        others.peek()?;
        Some(suffix(
            &self.entries[i].path,
            others.map(|e| e.path.as_path()),
        ))
    }
}

#[test]
fn shortest_distinct_parent_or_file_type() {
    let label = |a: &str, b: &str| suffix(Path::new(a), [Path::new(b)].into_iter());
    assert_eq!(
        label("Local/Tools/Foo.exe", "Portable/Tools/Foo.exe"),
        Path::new("Local").join("Tools").to_string_lossy()
    );
    assert_eq!(label("Work/Foo.lnk", "Work/Foo.exe"), "Work · LNK");
    assert_eq!(label("Work/Foo.exe", "Beta/Foo.exe"), "Work");
}
