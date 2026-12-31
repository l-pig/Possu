//! The learning connection and hot ranking cache belong exclusively to the index worker.
use rusqlite::{Connection, Result, params};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Off,
    Paused,
    Active,
}

#[derive(Default)]
pub(super) struct Panel {
    pub summary: Option<(usize, u64)>,
    pub confirm: bool,
    pub focus: Option<Mode>,
    pub focus_clear: bool,
    pub status: &'static str,
}

pub(super) enum Action {
    Set(Mode),
    Open(String, PathBuf),
    Clear,
}

const LIMIT: usize = 10_000;
const MONTH: f64 = 30. * 86400.;
type Id = [u8; 32];
const GLOBAL: Id = [0; 32];
type Key = (Id, Id);
#[derive(Clone, Copy)]
struct Stat {
    weight: f64,
    last: i64,
}

impl Stat {
    fn decay(self, now: i64) -> f64 {
        (-(now.saturating_sub(self.last).max(0) as f64) / MONTH).exp2()
    }
    fn frequency(self, now: i64) -> f64 {
        self.weight * self.decay(now)
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn target(salt: &Id, dir: &Path, name: &OsStr) -> Id {
    Sha256::new()
        .chain_update(salt)
        .chain_update(b"path\0")
        .chain_update(dir.as_os_str().as_encoded_bytes())
        .chain_update([0])
        .chain_update(name.as_encoded_bytes())
        .finalize()
        .into()
}
fn term(salt: &Id, input: &str) -> Id {
    if input.trim().is_empty() {
        return GLOBAL;
    }
    Sha256::new()
        .chain_update(salt)
        .chain_update(b"query\0")
        .chain_update(input.trim().to_lowercase())
        .finalize()
        .into()
}

struct Store {
    db: Connection,
    salt: Id,
    stats: HashMap<Key, Stat>,
}
impl Store {
    fn open(path: &Path, create: bool) -> Result<Option<Self>> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_millis(250))?;
        db.pragma_update(None, "secure_delete", true)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            // A fresh preferences database has no learning tables yet.
            0 if !create => return Ok(None),
            0 => db.execute_batch(
                "BEGIN IMMEDIATE;
                CREATE TABLE learning_meta(salt BLOB NOT NULL);
                INSERT INTO learning_meta VALUES(randomblob(32));
                CREATE TABLE usage_stats(
                    target BLOB NOT NULL, term BLOB NOT NULL,
                    weight REAL NOT NULL, last_open INTEGER NOT NULL,
                    PRIMARY KEY(target,term)) WITHOUT ROWID;
                CREATE INDEX usage_age ON usage_stats(last_open);
                PRAGMA user_version=1;
                COMMIT;",
            )?,
            1 => (),
            _ => return Err(rusqlite::Error::InvalidQuery),
        }
        let salt = db.query_row("SELECT salt FROM learning_meta", [], |r| r.get(0))?;
        let stats = db
            .prepare(
                "SELECT target,term,weight,last_open FROM usage_stats
             ORDER BY last_open DESC LIMIT ?",
            )?
            .query_map([LIMIT], |r| {
                let stat = Stat {
                    weight: r.get(2)?,
                    last: r.get(3)?,
                };
                Ok(((r.get(0)?, r.get(1)?), stat))
            })?
            .collect::<Result<_>>()?;
        Ok(Some(Self { db, salt, stats }))
    }

    fn record(&mut self, input: &str, path: &Path, time: i64) -> Result<()> {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return Ok(());
        };
        let id = target(&self.salt, dir, name);
        let query = term(&self.salt, input);
        let tx = self.db.transaction()?;
        let mut changed = Vec::with_capacity(2);
        // One transaction per launch, including both aggregates. Never journal raw input.
        for key in std::iter::once((id, GLOBAL)).chain((query != GLOBAL).then_some((id, query))) {
            let weight = self.stats.get(&key).map_or(0., |s| s.frequency(time)) + 1.;
            tx.execute(
                "INSERT OR REPLACE INTO usage_stats VALUES(?,?,?,?)",
                params![key.0, key.1, weight, time],
            )?;
            changed.push((key, Stat { weight, last: time }));
        }
        let mut evict = Vec::new();
        if self.stats.len() + changed.len() > LIMIT {
            evict = tx
                .prepare(
                    "SELECT target,term FROM usage_stats ORDER BY last_open DESC LIMIT -1 OFFSET ?",
                )?
                .query_map([LIMIT], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?)))?
                .collect::<Result<Vec<_>>>()?;
            for (id, q) in &evict {
                tx.execute(
                    "DELETE FROM usage_stats WHERE target=? AND term=?",
                    params![id, q],
                )?;
            }
        }
        tx.commit()?;
        self.stats.extend(changed);
        for key in evict {
            self.stats.remove(&key);
        }
        Ok(())
    }
    fn clear(&mut self) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM usage_stats", [])?;
        tx.execute("UPDATE learning_meta SET salt=randomblob(32)", [])?;
        let salt = tx.query_row("SELECT salt FROM learning_meta", [], |r| r.get(0))?;
        tx.commit()?;
        self.salt = salt;
        self.stats.clear();
        Ok(())
    }
    fn score(&self, query: Id, id: Id, time: i64) -> u16 {
        let global = self.stats.get(&(id, GLOBAL));
        let local = (query != GLOBAL)
            .then(|| self.stats.get(&(id, query)))
            .flatten();
        let freq = |s: Option<&Stat>| {
            s.map_or(0., |s| {
                let n = s.frequency(time);
                n / (n + 2.)
            })
        };
        (250. * freq(local) + 150. * freq(global) + 100. * global.map_or(0., |s| s.decay(time)))
            .round() as u16
    }
}

#[derive(Default)]
pub(super) struct State {
    mode: Mode,
    store: Option<Store>,
}
impl State {
    pub fn update(&mut self, action: Action, path: &Path) -> Result<(usize, u64)> {
        if let Action::Set(mode) = action {
            self.mode = mode;
        }
        if self.store.is_none() {
            if self.mode != Mode::Active
                && !path
                    .try_exists()
                    .map_err(|_| rusqlite::Error::InvalidPath(path.into()))?
            {
                return Ok((0, 0));
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|_| rusqlite::Error::InvalidPath(parent.into()))?;
            }
            self.store = Store::open(path, self.mode == Mode::Active)?;
        }
        let Some(store) = self.store.as_mut() else {
            return Ok((0, 0));
        };
        match action {
            Action::Open(q, p) if self.mode == Mode::Active => store.record(&q, &p, now())?,
            Action::Clear => store.clear()?,
            _ => (),
        }
        let rows = store.stats.len();
        let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
        if self.mode == Mode::Off {
            self.store = None;
        }
        Ok((rows, bytes))
    }
    pub fn ranker(&self, input: &str) -> Option<impl Fn(&Path, &OsStr) -> u16 + '_> {
        let store = self.store.as_ref()?;
        if self.mode == Mode::Off || store.stats.is_empty() {
            return None;
        }
        let query = term(&store.salt, input);
        let time = now();
        Some(move |dir: &Path, name: &OsStr| {
            store.score(query, target(&store.salt, dir, name), time)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learning_and_preferences_share_database() {
        use possu_core::preferences::Profile;
        for preferences_first in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let db = root.join("data/possu.db");
            let mut state = State::default();
            if preferences_first {
                Profile::load(root).unwrap();
                assert_eq!(state.update(Action::Set(Mode::Off), &db).unwrap(), (0, 0));
                assert_eq!(
                    Connection::open(&db)
                        .unwrap()
                        .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                        .unwrap(),
                    0
                );
            }
            state.update(Action::Set(Mode::Active), &db).unwrap();
            state
                .update(Action::Open("term".into(), "app.exe".into()), &db)
                .unwrap();
            let mut prefs = Profile::load(root).unwrap();
            prefs.rules.push("tmp/".into());
            prefs.save(root).unwrap();
            drop(state);
            let mut state = State::default();
            assert!(state.update(Action::Set(Mode::Active), &db).unwrap().0 > 0);
            assert_eq!(state.update(Action::Clear, &db).unwrap().0, 0);
            assert_eq!(Profile::load(root).unwrap(), prefs);
        }
    }

    #[test]
    fn restart_pause_disable_clear_and_privacy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/possu.db");
        let mut state = State::default();
        let sample = || {
            Action::Open(
                " MySecretQuery ".into(),
                PathBuf::from("folder/private-document.txt"),
            )
        };
        let score = |s: &State, q: &str| {
            s.ranker(q).unwrap()(Path::new("folder"), OsStr::new("private-document.txt"))
        };
        assert_eq!(state.update(Action::Set(Mode::Off), &path).unwrap(), (0, 0));
        assert!(!path.exists());
        state.update(Action::Set(Mode::Active), &path).unwrap();
        assert_eq!(state.update(sample(), &path).unwrap().0, 2);
        let first = score(&state, "mysecretquery");
        assert!(first > score(&state, "other"));
        assert_eq!(
            state.ranker("other").unwrap()(
                Path::new("another"),
                OsStr::new("private-document.txt")
            ),
            0
        );
        drop(state);
        let bytes = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        assert!(!text.contains("mysecretquery") && !text.contains("private-document"));
        let mut state = State::default();
        state.update(Action::Set(Mode::Paused), &path).unwrap();
        state.update(sample(), &path).unwrap();
        assert_eq!(score(&state, "mysecretquery"), first);
        state.update(Action::Set(Mode::Active), &path).unwrap();
        state.update(sample(), &path).unwrap();
        assert!(score(&state, "mysecretquery") > first);
        state.update(Action::Set(Mode::Off), &path).unwrap();
        assert!(state.ranker("other").is_none());
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE unrelated(value); INSERT INTO unrelated VALUES(7);")
            .unwrap();
        assert_eq!(state.update(Action::Clear, &path).unwrap().0, 0);
        state.update(Action::Set(Mode::Active), &path).unwrap();
        assert!(state.ranker("mysecretquery").is_none());
        assert_eq!(
            db.query_row("SELECT value FROM unrelated", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            7
        );
    }

    #[test]
    fn decay_and_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("possu.db");
        let mut store = Store::open(&path, true).unwrap().unwrap();
        let p = Path::new("demo/files");
        store.record("first", p, 0).unwrap();
        let id = target(&store.salt, p.parent().unwrap(), p.file_name().unwrap());
        let q = term(&store.salt, "first");
        assert!((store.stats[&(id, q)].frequency(MONTH as i64) - 0.5).abs() < 1e-9);
        assert!(store.score(q, id, 0) > store.score(q, id, MONTH as i64));
        store.db.execute_batch("CREATE TRIGGER reject_term BEFORE INSERT ON usage_stats WHEN NEW.term != zeroblob(32) BEGIN SELECT RAISE(ABORT,'simulated failure'); END;").unwrap();
        assert!(store.record("second", p, 1).is_err());
        assert_eq!(store.stats[&(id, GLOBAL)].last, 0);
        drop(store);
        let store = Store::open(&path, true).unwrap().unwrap();
        assert_eq!(store.stats[&(id, GLOBAL)].last, 0);
        assert_eq!(store.stats.len(), 2);
    }

    #[test]
    fn persisted_preferences_reorder_real_search_results_by_query() {
        use possu_search::{Filter, Index};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let a = root.join("visual-alpha.txt");
        let b = root.join("visual-beta.txt");
        for path in [&a, &b] {
            std::fs::write(path, "test").unwrap();
        }
        let mut index = Index::directories(vec![(root, false)], vec![]);
        while index.scanning() {
            index.step();
        }
        let db = tmp.path().join("possu.db");
        let mut state = State::default();
        let mut first = |s: &State, q: &str| {
            let f = s.ranker(q);
            index
                .find_ranked(
                    q,
                    Filter::All,
                    &Default::default(),
                    0,
                    f.as_ref().map(|f| f as &possu_search::Boost<'_>),
                )
                .entries
                .remove(0)
                .path
        };
        assert_eq!(first(&state, "vi"), a);
        state.update(Action::Set(Mode::Active), &db).unwrap();
        state
            .update(Action::Open("vis".into(), a.clone()), &db)
            .unwrap();
        state
            .update(Action::Open("vi".into(), b.clone()), &db)
            .unwrap();
        drop(state);
        let mut state = State::default();
        state.update(Action::Set(Mode::Paused), &db).unwrap();
        assert_eq!(first(&state, "VI"), b);
        assert_eq!(first(&state, "vis"), a);
        state.update(Action::Clear, &db).unwrap();
        assert_eq!(first(&state, "vi"), a);
    }

    #[test]
    fn unsupported_schema_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("possu.db");
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", 42).unwrap();
        let mut state = State::default();
        assert!(state.update(Action::Set(Mode::Active), &path).is_err());
        assert!(state.ranker("query").is_none());
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            42
        );
    }
}
