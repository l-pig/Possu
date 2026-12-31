//! Preferences share data/possu.db with learning. Only the learning store owns user_version.
use rusqlite::{Connection, Result, TransactionBehavior, params};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Default, PartialEq)]
pub struct Profile {
    pub settings: BTreeMap<String, String>,
    pub keys: [Option<String>; 9],
    pub disabled_keys: [bool; 4],
    pub direct: Vec<(String, PathBuf)>,
    pub extra: Vec<PathBuf>,
    pub disabled: HashSet<PathBuf>,
    pub rules: Vec<String>,
}

impl Profile {
    pub fn legacy(data: &str) -> Self {
        let mut p = Self::default();
        for (kind, value) in data.lines().filter_map(|l| l.split_once('=')) {
            match kind {
                "key" => {
                    if let Some((i, key)) = value.split_once('|')
                        && let Ok(i) = i.parse::<usize>()
                        && let Some(slot) = p.keys.get_mut(i)
                    {
                        *slot = Some(key.into());
                    }
                }
                "off" => {
                    if let Ok(i) = value.parse::<usize>()
                        && let Some(slot) = p.disabled_keys.get_mut(i)
                    {
                        *slot = true;
                    }
                }
                "direct" => {
                    if let Some((key, path)) = value.split_once('|') {
                        p.direct.push((key.into(), path.into()));
                    }
                }
                "disabled" => {
                    p.disabled.insert(value.into());
                }
                "extra" => p.extra.push(value.into()),
                "rule" => p.rules.push(value.into()),
                _ => {
                    p.settings.insert(kind.into(), value.into());
                }
            }
        }
        p
    }

    fn read(db: &Connection) -> Result<Self> {
        let mut p = Self::default();
        let mut stmt = db.prepare("SELECT name,value FROM settings")?;
        for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (k, v) = row?;
            p.settings.insert(k, v);
        }
        let mut stmt =
            db.prepare("SELECT slot,chord,disabled,target FROM shortcuts ORDER BY slot")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let slot: usize = row.get(0)?;
            if let Some(path) = row.get::<_, Option<String>>(3)? {
                p.direct.push((row.get(1)?, path.into()));
            } else if let Some(key) = p.keys.get_mut(slot) {
                *key = row.get(1)?;
                if let Some(off) = p.disabled_keys.get_mut(slot) {
                    *off = row.get(2)?;
                }
            }
        }
        let mut stmt = db.prepare("SELECT path,disabled FROM search_paths ORDER BY position")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let path = PathBuf::from(row.get::<_, String>(0)?);
            if row.get(1)? {
                p.disabled.insert(path);
            } else {
                p.extra.push(path);
            }
        }
        p.rules = db
            .prepare("SELECT pattern FROM exclude_rules ORDER BY position")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_>>()?;
        Ok(p)
    }

    fn write(&self, db: &Connection) -> Result<()> {
        db.execute_batch(
            "DELETE FROM settings; DELETE FROM shortcuts;
                          DELETE FROM search_paths; DELETE FROM exclude_rules;",
        )?;
        let mut setting = db.prepare("INSERT INTO settings(name,value) VALUES(?,?)")?;
        for (name, value) in &self.settings {
            setting.execute([name, value])?;
        }
        let mut shortcut =
            db.prepare("INSERT INTO shortcuts(slot,chord,disabled,target) VALUES(?,?,?,?)")?;
        for (i, key) in self.keys.iter().enumerate() {
            let off = self.disabled_keys.get(i).copied().unwrap_or(false);
            shortcut.execute(params![i, key, off, None::<String>])?;
        }
        for (i, (key, path)) in self.direct.iter().enumerate() {
            shortcut.execute(params![
                self.keys.len() + i,
                key,
                false,
                path.to_string_lossy()
            ])?;
        }
        let mut path = db.prepare("INSERT INTO search_paths(path,disabled) VALUES(?,?)")?;
        for (p, off) in self
            .extra
            .iter()
            .map(|p| (p, false))
            .chain(self.disabled.iter().map(|p| (p, true)))
        {
            path.execute(params![p.to_string_lossy(), off])?;
        }
        let mut rule = db.prepare("INSERT INTO exclude_rules(pattern) VALUES(?)")?;
        for pattern in &self.rules {
            rule.execute([pattern])?;
        }
        Ok(())
    }

    pub fn load(root: &Path) -> io::Result<Self> {
        let mut db = open(root)?;
        let tx = db.transaction().map_err(io::Error::other)?;
        if initialized(&tx).map_err(io::Error::other)? {
            return Self::read(&tx).map_err(io::Error::other);
        }
        drop(tx);
        // Recheck after taking the write lock. Multiple launchers may start together.
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(io::Error::other)?;
        if !initialized(&tx).map_err(io::Error::other)? {
            let old = match fs::read_to_string(root.join("preferences.txt")) {
                Ok(s) => Self::legacy(&s),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
                Err(e) => return Err(e),
            };
            tx.execute_batch("CREATE TABLE settings(name TEXT PRIMARY KEY NOT NULL,value TEXT NOT NULL);
                CREATE TABLE shortcuts(slot INTEGER PRIMARY KEY,chord TEXT,disabled INTEGER NOT NULL,target TEXT);
                CREATE TABLE search_paths(position INTEGER PRIMARY KEY,path TEXT NOT NULL,disabled INTEGER NOT NULL);
                CREATE TABLE exclude_rules(position INTEGER PRIMARY KEY,pattern TEXT NOT NULL);").map_err(io::Error::other)?;
            old.write(&tx).map_err(io::Error::other)?;
        }
        let profile = Self::read(&tx).map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)?;
        Ok(profile)
    }

    pub fn save(&self, root: &Path) -> io::Result<()> {
        let mut db = open(root)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(io::Error::other)?;
        self.write(&tx).map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)
    }
}

fn initialized(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='settings')",
        [],
        |r| r.get(0),
    )
}

fn open(root: &Path) -> io::Result<Connection> {
    let dir = root.join("data");
    fs::create_dir_all(&dir)?;
    let db = Connection::open(dir.join("possu.db")).map_err(io::Error::other)?;
    db.busy_timeout(Duration::from_millis(500))
        .map_err(io::Error::other)?;
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(io::Error::other)?;
    if !matches!(version, 0 | 1) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(db)
}

/// Screenshot and pin processes only need one chord and never initiate migration.
pub fn shortcut(root: &Path, slot: usize) -> io::Result<Option<String>> {
    let path = root.join("data/possu.db");
    if path.try_exists()? {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(io::Error::other)?;
        db.busy_timeout(Duration::from_millis(500))
            .map_err(io::Error::other)?;
        if initialized(&db).map_err(io::Error::other)? {
            return db
                .query_row(
                    "SELECT chord FROM shortcuts WHERE slot=? AND target IS NULL",
                    [slot],
                    |r| r.get(0),
                )
                .map_err(io::Error::other);
        }
    }
    let data = match fs::read_to_string(root.join("preferences.txt")) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Profile::legacy(&data).keys.get(slot).cloned().flatten())
}

#[cfg(test)]
mod tests;
