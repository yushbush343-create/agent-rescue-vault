//! SQLite persistence for trusted app-private state. Never open a database from a synced vault.
//! Legacy JSON is a read-only import source after migration; never run both backends as writers.
use super::{
    MAX_BYTES, Project, RescueError, Result, Store, decode_project, encode_project,
    interrupt_stopped, validate_id,
};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

const DB_NAME: &str = "agent-rescue.sqlite3";
const SCHEMA: i64 = 1;
const APP_ID: i64 = 0x4152_4553;

pub struct DatabaseStore {
    root: PathBuf,
}
impl DatabaseStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    fn connect(&self) -> Result<Connection> {
        fs::create_dir_all(&self.root)?;
        let path = self.root.join(DB_NAME);
        // App-private dir is the security boundary. Refuse non-regular leaf files as defense in depth.
        for name in [
            DB_NAME,
            "agent-rescue.sqlite3-journal",
            "agent-rescue.sqlite3-wal",
            "agent-rescue.sqlite3-shm",
        ] {
            match fs::symlink_metadata(self.root.join(name)) {
                Ok(m) if !m.is_file() => {
                    return Err(RescueError::Invalid("nonregular database file"));
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        let mut c = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        c.busy_timeout(Duration::from_secs(2))?;
        c.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = c.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let app: i64 = c.pragma_query_value(None, "application_id", |r| r.get(0))?;
        if version == 0 && app == 0 {
            let count: i64 = c.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )?;
            if count != 0 {
                return Err(RescueError::Invalid("unrecognized database"));
            }
        } else if version != SCHEMA || app != APP_ID {
            return Err(RescueError::Invalid("unknown database schema"));
        }
        c.pragma_update(None, "journal_mode", "DELETE")?;
        c.pragma_update(None, "synchronous", "EXTRA")?;
        // Schema initialization is itself transactional and incompatible DBs fail closed.
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let app: i64 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
        if version == 0 && app == 0 {
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )?;
            if count != 0 {
                return Err(RescueError::Invalid("unrecognized database"));
            }
            tx.execute_batch("CREATE TABLE projects (id TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0), payload BLOB NOT NULL CHECK(length(payload) <= 4194304), legacy_digest TEXT);")?;
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.pragma_update(None, "user_version", SCHEMA)?;
        } else if version != SCHEMA || app != APP_ID {
            return Err(RescueError::Invalid("unknown database schema"));
        }
        tx.commit()?;
        Ok(c)
    }
    fn read(tx: &Transaction<'_>, id: &str) -> Result<Option<Project>> {
        let row = tx
            .query_row(
                "SELECT revision,payload FROM projects WHERE id=?1",
                params![id],
                |r| {
                    let revision: i64 = r.get(0)?;
                    let bytes = r.get_ref(1)?.as_blob()?;
                    if bytes.len() as u64 > MAX_BYTES {
                        return Err(rusqlite::Error::InvalidQuery);
                    }
                    Ok((revision, bytes.to_vec()))
                },
            )
            .optional()?;
        match row {
            Some((rev, raw)) => {
                let p = decode_project(id, &raw)?;
                if u64::try_from(rev).ok() != Some(p.revision()) {
                    return Err(RescueError::Integrity);
                }
                Ok(Some(p))
            }
            None => Ok(None),
        }
    }
    fn import(&self, tx: &Transaction<'_>, id: &str) -> Result<Option<Project>> {
        validate_id(id)?;
        if let Some(p) = Self::read(tx, id)? {
            return Ok(Some(p));
        }
        // Lock the legacy store while copying exact checked bytes. Import preserves source.
        let old = Store::new(&self.root);
        let _lock = old.lock()?;
        let p = match old.load_unlocked(id) {
            Ok(p) => p,
            Err(RescueError::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let raw = encode_project(&p)?;
        let revision =
            i64::try_from(p.revision()).map_err(|_| RescueError::Invalid("revision overflow"))?;
        tx.execute(
            "INSERT INTO projects(id,revision,payload,legacy_digest)VALUES(?1,?2,?3,?4)",
            params![id, revision, &raw, blake3::hash(&raw).to_hex().as_str()],
        )?;
        if Self::read(tx, id)?.as_ref() != Some(&p) {
            return Err(RescueError::Integrity);
        }
        Ok(Some(p))
    }
    pub fn load(&self, id: &str) -> Result<Project> {
        validate_id(id)?;
        let mut c = self.connect()?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let p = self
            .import(&tx, id)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "project not found"))?;
        tx.commit()?;
        Ok(p)
    }
    fn save_in(&self, tx: &Transaction<'_>, p: &Project, expected: Option<u64>) -> Result<Project> {
        p.validate()?;
        let old = self.import(tx, p.id())?.map(|p| p.revision());
        if old != expected || p.revision() != expected.unwrap_or(0) {
            return Err(RescueError::Conflict {
                expected,
                actual: old,
            });
        }
        let mut next = p.clone();
        next.revision = old
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(RescueError::Invalid("revision overflow"))?;
        let revision = i64::try_from(next.revision())
            .map_err(|_| RescueError::Invalid("revision overflow"))?;
        let bytes = encode_project(&next)?;
        if old.is_none() {
            tx.execute(
                "INSERT INTO projects(id,revision,payload)VALUES(?1,?2,?3)",
                params![next.id(), revision, bytes],
            )?;
        } else {
            let expected = i64::try_from(expected.unwrap())
                .map_err(|_| RescueError::Invalid("revision overflow"))?;
            let n = tx.execute(
                "UPDATE projects SET revision=?1,payload=?2 WHERE id=?3 AND revision=?4",
                params![revision, bytes, next.id(), expected],
            )?;
            if n != 1 {
                return Err(RescueError::Integrity);
            }
        }
        Ok(next)
    }
    pub fn save(&self, p: &Project, expected: Option<u64>) -> Result<Project> {
        let mut c = self.connect()?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let p = self.save_in(&tx, p, expected)?;
        tx.commit()?;
        Ok(p)
    }
    /// Only for execution explicitly established stopped. Does not execute work.
    pub fn recover(&self, id: &str) -> Result<Project> {
        let mut c = self.connect()?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut p = self
            .import(&tx, id)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "project not found"))?;
        if interrupt_stopped(&mut p)? {
            p = self.save_in(&tx, &p, Some(p.revision()))?;
        }
        tx.commit()?;
        Ok(p)
    }
    pub fn integrity_check(&self) -> Result<String> {
        let c = self.connect()?;
        Ok(c.pragma_query_value(None, "integrity_check", |r| r.get(0))?)
    }
    pub fn sqlite_version(&self) -> Result<String> {
        let c = self.connect()?;
        Ok(c.query_row("SELECT sqlite_version()", [], |r| r.get(0))?)
    }
}
