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
const SCHEMA: i64 = 2;
const HANDOFF_TABLE: &str = "CREATE TABLE handoffs (project_id TEXT NOT NULL REFERENCES projects(id), task_id TEXT NOT NULL, source_revision INTEGER NOT NULL CHECK(source_revision>0), result_revision INTEGER NOT NULL CHECK(result_revision=source_revision+1), to_agent TEXT NOT NULL, payload BLOB NOT NULL CHECK(length(payload)<=131072), snapshot BLOB NOT NULL CHECK(length(snapshot)<=4194304), PRIMARY KEY(project_id,task_id,source_revision));";
const APP_ID: i64 = 0x4152_4553;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffReceipt {
    pub package: crate::recovery::RecoveryPackage,
    pub to_agent: String,
    pub result_revision: u64,
}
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
        } else if !(1..=SCHEMA).contains(&version) || app != APP_ID {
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
            tx.execute_batch(HANDOFF_TABLE)?;
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.pragma_update(None, "user_version", SCHEMA)?;
        } else if version == 1 && app == APP_ID {
            tx.execute_batch(HANDOFF_TABLE)?;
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
    /// Save source package, immutable snapshot and ownership transfer as one transaction.
    /// Limited to explicit local simulations; never starts external execution.
    pub fn handoff_simulated(
        &self,
        project: &str,
        task: &str,
        from: &str,
        to: &str,
        expected: u64,
        context: crate::recovery::RecoveryContext,
    ) -> Result<(Project, HandoffReceipt)> {
        validate_id(project)?;
        validate_id(task)?;
        validate_id(from)?;
        validate_id(to)?;
        let mut c = self.connect()?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let p = self
            .import(&tx, project)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "project not found"))?;
        if p.revision() != expected {
            return Err(RescueError::Conflict {
                expected: Some(expected),
                actual: Some(p.revision()),
            });
        }
        let package = crate::recovery::RecoveryPackage::create(&p, task, context)?;
        let snapshot = encode_project(&p)?;
        let mut next = p.clone();
        crate::simulation::reassign(&mut next, task, from, to)?;
        let next = self.save_in(&tx, &next, Some(expected))?;
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM handoffs WHERE project_id=?1",
            params![project],
            |r| r.get(0),
        )?;
        if count >= 128 {
            return Err(RescueError::Invalid("handoff history limit"));
        }
        let result_revision = next.revision();
        tx.execute("INSERT INTO handoffs(project_id,task_id,source_revision,result_revision,to_agent,payload,snapshot)VALUES(?1,?2,?3,?4,?5,?6,?7)",params![project,task,i64::try_from(expected).map_err(|_|RescueError::Invalid("revision overflow"))?,i64::try_from(result_revision).map_err(|_|RescueError::Invalid("revision overflow"))?,to,package.to_json()?,snapshot])?;
        tx.commit()?;
        Ok((
            next,
            HandoffReceipt {
                package,
                to_agent: to.into(),
                result_revision,
            },
        ))
    }
    /// Retrieve the most recent durable handoff for a task. Records are immutable;
    /// the selected receipt is validated exactly as a revision-specific receipt.
    pub fn latest_handoff_receipt(
        &self,
        project: &str,
        task: &str,
    ) -> Result<Option<HandoffReceipt>> {
        validate_id(project)?;
        validate_id(task)?;
        let c = self.connect()?;
        let revision: Option<i64> = c.query_row(
            "SELECT source_revision FROM handoffs WHERE project_id=?1 AND task_id=?2 ORDER BY source_revision DESC LIMIT 1",
            params![project, task], |r| r.get(0)).optional()?;
        revision
            .map(|rev| {
                let rev = u64::try_from(rev).map_err(|_| RescueError::Integrity)?;
                self.handoff_receipt(project, task, rev)
            })
            .transpose()
    }
    pub fn handoff_receipt(
        &self,
        project: &str,
        task: &str,
        source_revision: u64,
    ) -> Result<HandoffReceipt> {
        validate_id(project)?;
        validate_id(task)?;
        let c = self.connect()?;
        let (result_revision,to_agent,payload,snapshot):(i64,String,Vec<u8>,Vec<u8>)=c.query_row("SELECT result_revision,to_agent,payload,snapshot FROM handoffs WHERE project_id=?1 AND task_id=?2 AND source_revision=?3",params![project,task,i64::try_from(source_revision).map_err(|_|RescueError::Invalid("revision overflow"))?],|r|{
            let payload=r.get_ref(2)?.as_blob()?;
            let snapshot=r.get_ref(3)?.as_blob()?;
            if payload.len()>crate::recovery::MAX_PACKAGE_BYTES||snapshot.len() as u64>MAX_BYTES{return Err(rusqlite::Error::InvalidQuery)}
            Ok((r.get(0)?,r.get(1)?,payload.to_vec(),snapshot.to_vec()))
        })?;
        validate_id(&to_agent)?;
        let result_revision = u64::try_from(result_revision).map_err(|_| RescueError::Integrity)?;
        if source_revision.checked_add(1) != Some(result_revision) {
            return Err(RescueError::Integrity);
        }
        let package = crate::recovery::RecoveryPackage::from_json(&payload)?;
        let p = decode_project(project, &snapshot)?;
        if package.project_revision() != source_revision || package.task_id() != task {
            return Err(RescueError::Integrity);
        }
        package.validate_against(&p)?;
        // Independently enforce that the same handoff was valid for the recorded state.
        let from = package.assignee().ok_or(RescueError::Integrity)?.to_owned();
        let mut candidate = p;
        crate::simulation::reassign(&mut candidate, task, &from, &to_agent)?;
        Ok(HandoffReceipt {
            package,
            to_agent,
            result_revision,
        })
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
