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
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

const DB_NAME: &str = "agent-rescue.sqlite3";
const SCHEMA: i64 = 3;
const RECOVERY_TABLE: &str = "CREATE TABLE recovery_checkpoints(project_id TEXT NOT NULL REFERENCES projects(id),task_id TEXT NOT NULL,source_revision INTEGER NOT NULL CHECK(source_revision>0),payload BLOB NOT NULL CHECK(length(payload)<=131072),snapshot BLOB NOT NULL CHECK(length(snapshot)<=4194304),PRIMARY KEY(project_id,task_id,source_revision));";
const HANDOFF_TABLE: &str = "CREATE TABLE handoffs (project_id TEXT NOT NULL REFERENCES projects(id), task_id TEXT NOT NULL, source_revision INTEGER NOT NULL CHECK(source_revision>0), result_revision INTEGER NOT NULL CHECK(result_revision=source_revision+1), to_agent TEXT NOT NULL, payload BLOB NOT NULL CHECK(length(payload)<=131072), snapshot BLOB NOT NULL CHECK(length(snapshot)<=4194304), PRIMARY KEY(project_id,task_id,source_revision));";
const APP_ID: i64 = 0x4152_4553;
pub const MAX_CATALOG_PROJECTS: usize = 256;
const MAX_CATALOG_ENTRIES: usize = 4096;

/// The authoritative storage source observed during catalog discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSource {
    Database,
    Legacy,
}

/// Bounded metadata only. Load the project again to operate on its latest
/// revision; this list is not a lease or permission to modify a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSummary {
    pub id: String,
    pub title: String,
    pub revision: u64,
    pub task_count: usize,
    pub agent_count: usize,
    pub source: ProjectSource,
}

impl ProjectSummary {
    fn from_project(p: &Project, source: ProjectSource) -> Self {
        Self {
            id: p.id().into(),
            title: p.title().into(),
            revision: p.revision(),
            task_count: p.tasks().len(),
            agent_count: p.agents().agents().len(),
            source,
        }
    }
}

/// Validated projects and unreadable checkpoint IDs, sorted independently by ID.
/// Unreadable entries are not selectable as valid projects.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProjectCatalog {
    pub projects: Vec<ProjectSummary>,
    pub unreadable: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffReceipt {
    pub package: crate::recovery::RecoveryPackage,
    pub to_agent: String,
    pub result_revision: u64,
}
struct CatalogCandidates {
    database: BTreeSet<String>,
    legacy: BTreeSet<String>,
    nonregular: BTreeSet<String>,
}
impl CatalogCandidates {
    fn count(&self) -> usize {
        self.database.len() + self.legacy.len()
    }
}

/// Private context review identity, never serialized or logged.
#[derive(PartialEq, Eq)]
pub(crate) struct ContextDatabaseIdentity {
    canonical_root: PathBuf,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}
impl ContextDatabaseIdentity {
    /// App-private keyed scope token; never persist raw database paths/inodes.
    pub(crate) fn scope_fingerprint(&self, key: &[u8; 32]) -> String {
        let mut hash = blake3::Hasher::new_keyed(key);
        hash.update(b"agent-rescue/sync-database-scope/v1\0");
        let root = self.canonical_root.as_os_str().as_encoded_bytes();
        hash.update(&(root.len() as u64).to_le_bytes());
        hash.update(root);
        #[cfg(unix)]
        {
            hash.update(&self.device.to_le_bytes());
            hash.update(&self.inode.to_le_bytes());
        }
        hash.finalize().to_hex().to_string()
    }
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
    pub(crate) fn context_identity(&self) -> Result<ContextDatabaseIdentity> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(RescueError::Invalid("database root must be a directory"));
        }
        let root = fs::canonicalize(&self.root)?;
        let metadata = fs::symlink_metadata(root.join(DB_NAME))?;
        if !metadata.is_file() {
            return Err(RescueError::Invalid("nonregular database file"));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(ContextDatabaseIdentity {
            canonical_root: root,
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
        })
    }
    /// Validate one existing project and bind its database identity without
    /// creating, migrating or importing anything. Only the app's current
    /// rollback-journal format is supported by this read-only observer.
    pub(crate) fn existing_project_identity(&self, id: &str) -> Result<ContextDatabaseIdentity> {
        use std::io::Read;
        validate_id(id)?;
        let identity = self.context_identity()?;
        let root = &identity.canonical_root;
        let path = root.join(DB_NAME);
        // Refuse WAL or stale/in-progress rollback sidecars instead of letting
        // SQLite recovery create or update private storage during a listing.
        let sidecars_absent = || -> Result<()> {
            for name in [
                "agent-rescue.sqlite3-journal",
                "agent-rescue.sqlite3-wal",
                "agent-rescue.sqlite3-shm",
            ] {
                match fs::symlink_metadata(root.join(name)) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                    Ok(_) => {
                        return Err(RescueError::Invalid(
                            "database sidecar present; retry read-only listing later",
                        ));
                    }
                }
            }
            Ok(())
        };
        sidecars_absent()?;
        let mut file = crate::open_regular(fs::OpenOptions::new().read(true), &path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = file.metadata()?;
            if metadata.nlink() != 1
                || metadata.dev() != identity.device
                || metadata.ino() != identity.inode
            {
                return Err(RescueError::Invalid("unsafe or changed database identity"));
            }
        }
        let mut header = [0u8; 20];
        file.read_exact(&mut header)?;
        if &header[..16] != b"SQLite format 3\0" || header[18..20] != [1, 1] {
            return Err(RescueError::Invalid(
                "read-only listing requires rollback journal database",
            ));
        }
        let mut c = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        c.busy_timeout(Duration::from_secs(2))?;
        c.pragma_update(None, "trusted_schema", false)?;
        let tx = c.transaction()?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let app: i64 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
        if version != SCHEMA || app != APP_ID {
            return Err(RescueError::Invalid(
                "read-only listing requires current database schema",
            ));
        }
        Self::read(&tx, id)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "project not found"))?;
        tx.commit()?;
        sidecars_absent()?;
        if self.context_identity()? != identity {
            return Err(RescueError::Invalid(
                "database identity changed during read-only listing",
            ));
        }
        Ok(identity)
    }

    fn connect(&self) -> Result<Connection> {
        fs::create_dir_all(&self.root)?;
        // Android may expose its trusted internal storage through /data/user/0,
        // a system-controlled ancestor symlink. SQLite NOFOLLOW rejects *any*
        // symlink in the pathname, even when the database leaf is regular.
        // Resolve only the parent directory, never the database or sidecar leaf.
        // Keep the actual state directory non-symlinked; callers must supply a
        // trusted app-private root rather than a shared or attacker-controlled path.
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(RescueError::Invalid("database root must be a directory"));
        }
        let root = fs::canonicalize(&self.root)?;
        let path = root.join(DB_NAME);
        // App-private dir is the security boundary. Refuse non-regular leaf files as defense in depth.
        for name in [
            DB_NAME,
            "agent-rescue.sqlite3-journal",
            "agent-rescue.sqlite3-wal",
            "agent-rescue.sqlite3-shm",
        ] {
            match fs::symlink_metadata(root.join(name)) {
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
        // Read the header and schema in one consistent snapshot. Otherwise a
        // concurrent initial creator may commit between user_version and
        // application_id reads, making a valid database appear foreign.
        let preflight = c.transaction()?;
        let version: i64 = preflight.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let app: i64 = preflight.pragma_query_value(None, "application_id", |r| r.get(0))?;
        if version == 0 && app == 0 {
            let count: i64 = preflight.query_row(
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
        preflight.commit()?;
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
            tx.execute_batch(RECOVERY_TABLE)?;
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.pragma_update(None, "user_version", SCHEMA)?;
        } else if version == 1 && app == APP_ID {
            tx.execute_batch(HANDOFF_TABLE)?;
            tx.execute_batch(RECOVERY_TABLE)?;
            tx.pragma_update(None, "user_version", SCHEMA)?;
        } else if version == 2 && app == APP_ID {
            tx.execute_batch(RECOVERY_TABLE)?;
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
    // Caller must hold the SQLite transaction and the legacy store lock,
    // in that order, throughout discovery and any subsequent insertion.
    fn catalog_candidates(&self, tx: &Transaction<'_>) -> Result<CatalogCandidates> {
        let mut ids = BTreeSet::new();
        {
            // Keep malformed or hostile oversized IDs out of memory and the UI.
            let mut stmt = tx.prepare(
                "SELECT CASE WHEN length(CAST(id AS BLOB)) BETWEEN 1 AND 64 THEN id ELSE NULL END FROM projects ORDER BY id LIMIT ?1",
            )?;
            let mut rows = stmt.query([MAX_CATALOG_PROJECTS as i64 + 1])?;
            while let Some(row) = rows.next()? {
                let id: Option<String> = row.get(0)?;
                let id = id.ok_or(RescueError::Invalid("catalog project identifier"))?;
                validate_id(&id)?;
                ids.insert(id);
                if ids.len() > MAX_CATALOG_PROJECTS {
                    return Err(RescueError::Invalid("project catalog limit"));
                }
            }
        }
        let mut legacy_ids = BTreeSet::new();
        let mut nonregular = BTreeSet::new();
        for (index, entry) in fs::read_dir(&self.root)?.enumerate() {
            if index >= MAX_CATALOG_ENTRIES {
                return Err(RescueError::Invalid("project directory entry limit"));
            }
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".json")) else {
                continue;
            };
            if validate_id(id).is_err() || ids.contains(id) {
                continue;
            }
            legacy_ids.insert(id.to_owned());
            if ids.len() + legacy_ids.len() > MAX_CATALOG_PROJECTS {
                return Err(RescueError::Invalid("project catalog limit"));
            }
            if !entry.file_type()?.is_file() {
                // Do not follow symlinks, directories, sockets, or other leaves.
                nonregular.insert(id.to_owned());
            }
        }
        Ok(CatalogCandidates {
            database: ids,
            legacy: legacy_ids,
            nonregular,
        })
    }

    /// Discover saved projects without migrating legacy JSON checkpoints.
    /// SQLite always wins over an older JSON copy, even if its row is damaged.
    /// Bounds apply to the complete catalog; oversized catalogs fail explicitly
    /// rather than presenting a misleading truncated list. A discovered legacy
    /// checkpoint is imported transactionally only when it is loaded or saved.
    pub fn list_projects(&self) -> Result<ProjectCatalog> {
        let mut c = self.connect()?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Lock in the same order as import to keep both sources consistent.
        let legacy = Store::new(&self.root);
        let _lock = legacy.lock()?;
        let candidates = self.catalog_candidates(&tx)?;
        let mut catalog = ProjectCatalog::default();
        for id in candidates.database {
            match Self::read(&tx, &id) {
                Ok(Some(p)) => catalog
                    .projects
                    .push(ProjectSummary::from_project(&p, ProjectSource::Database)),
                _ => catalog.unreadable.push(id),
            }
        }
        for id in candidates.legacy {
            if candidates.nonregular.contains(&id) {
                catalog.unreadable.push(id);
                continue;
            }
            match legacy.load_unlocked(&id) {
                Ok(p) => catalog
                    .projects
                    .push(ProjectSummary::from_project(&p, ProjectSource::Legacy)),
                Err(_) => catalog.unreadable.push(id),
            }
        }
        catalog.projects.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        catalog.unreadable.sort_unstable();
        tx.commit()?;
        Ok(catalog)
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
            // Existing rows and legacy imports do not expand the catalog;
            // new IDs must fit the same bounds used by discovery. The SQLite
            // transaction serializes concurrent admissions, and the legacy
            // lock prevents a cooperating migration source from changing
            // between the capacity check and insertion.
            let legacy = Store::new(&self.root);
            let _lock = legacy.lock()?;
            let candidates = self.catalog_candidates(tx)?;
            if candidates.legacy.contains(next.id()) {
                // A legacy checkpoint appeared since import: don't shadow
                // it, and don't report success for a conflicting creation.
                return Err(RescueError::Invalid(
                    "legacy project appeared during creation",
                ));
            }
            if candidates.count() >= MAX_CATALOG_PROJECTS {
                return Err(RescueError::Invalid("project catalog limit"));
            }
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
    /// Persist a private, immutable checkpoint without transferring ownership,
    /// changing task state or increasing the project revision.
    pub fn save_recovery_checkpoint(
        &self,
        project: &str,
        task: &str,
        expected: u64,
        context: crate::recovery::RecoveryContext,
    ) -> Result<crate::recovery::RecoveryPackage> {
        validate_id(project)?;
        validate_id(task)?;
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
        let pack = crate::recovery::RecoveryPackage::create(&p, task, context)?;
        let revision =
            i64::try_from(expected).map_err(|_| RescueError::Invalid("revision overflow"))?;
        let existing:Option<Vec<u8>>=tx.query_row("SELECT payload FROM recovery_checkpoints WHERE project_id=?1 AND task_id=?2 AND source_revision=?3",params![project,task,revision],|r|{
            let bytes=r.get_ref(0)?.as_blob()?;if bytes.len()>crate::recovery::MAX_PACKAGE_BYTES{return Err(rusqlite::Error::InvalidQuery);}Ok(bytes.to_vec())
        }).optional()?;
        if let Some(bytes) = existing {
            let stored = crate::recovery::RecoveryPackage::from_json(&bytes)?;
            stored.validate_against(&p)?;
            if stored != pack {
                return Err(RescueError::Invalid(
                    "checkpoint already saved for this revision",
                ));
            }
            tx.commit()?;
            return Ok(stored);
        }
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM recovery_checkpoints WHERE project_id=?1",
            params![project],
            |r| r.get(0),
        )?;
        if count >= 128 {
            return Err(RescueError::Invalid("recovery checkpoint history limit"));
        }
        tx.execute("INSERT INTO recovery_checkpoints(project_id,task_id,source_revision,payload,snapshot)VALUES(?1,?2,?3,?4,?5)",params![project,task,revision,pack.to_json()?,encode_project(&p)?])?;
        tx.commit()?;
        Ok(pack)
    }
    /// List only immutable checkpoint revision IDs. Context remains private and
    /// is validated against the saved snapshot when individually opened.
    pub fn recovery_checkpoint_revisions(&self, project: &str, task: &str) -> Result<Vec<u64>> {
        validate_id(project)?;
        validate_id(task)?;
        let c = self.connect()?;
        let mut stmt=c.prepare("SELECT source_revision FROM recovery_checkpoints WHERE project_id=?1 AND task_id=?2 ORDER BY source_revision DESC LIMIT 129")?;
        let rows = stmt.query_map(params![project, task], |r| r.get::<_, i64>(0))?;
        let mut out = Vec::new();
        for value in rows {
            out.push(u64::try_from(value?).map_err(|_| RescueError::Integrity)?);
        }
        if out.len() > 128 || out.contains(&0) {
            return Err(RescueError::Integrity);
        }
        Ok(out)
    }
    /// Read a single historical checkpoint, independently validating source identity.
    pub fn recovery_checkpoint(
        &self,
        project: &str,
        task: &str,
        revision: u64,
    ) -> Result<crate::recovery::RecoveryPackage> {
        validate_id(project)?;
        validate_id(task)?;
        let c = self.connect()?;
        let rev = i64::try_from(revision).map_err(|_| RescueError::Invalid("revision overflow"))?;
        let (payload,snapshot):(Vec<u8>,Vec<u8>)=c.query_row("SELECT payload,snapshot FROM recovery_checkpoints WHERE project_id=?1 AND task_id=?2 AND source_revision=?3",params![project,task,rev],|r|{
            let a=r.get_ref(0)?.as_blob()?;let b=r.get_ref(1)?.as_blob()?;
            if a.len()>crate::recovery::MAX_PACKAGE_BYTES||b.len() as u64>MAX_BYTES{return Err(rusqlite::Error::InvalidQuery);}
            Ok((a.to_vec(),b.to_vec()))
        })?;
        let package = crate::recovery::RecoveryPackage::from_json(&payload)?;
        let p = decode_project(project, &snapshot)?;
        if package.task_id() != task || package.project_revision() != revision {
            return Err(RescueError::Integrity);
        }
        package.validate_against(&p)?;
        Ok(package)
    }
    /// Explicitly mark a running local simulation interrupted after its owner
    /// confirms that execution stopped. Never alters provider records.
    pub fn recover_local_task(&self, project: &str, task: &str, expected: u64) -> Result<Project> {
        validate_id(project)?;
        validate_id(task)?;
        let mut c = self.connect()?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut p = self
            .import(&tx, project)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "project not found"))?;
        if p.revision() != expected {
            return Err(RescueError::Conflict {
                expected: Some(expected),
                actual: Some(p.revision()),
            });
        }
        let owner = p
            .agents()
            .assignee(task)
            .ok_or(RescueError::Invalid("no current owner"))?
            .to_owned();
        crate::simulation::interrupt(&mut p, task, &owner)?;
        let saved = self.save_in(&tx, &p, Some(expected))?;
        tx.commit()?;
        Ok(saved)
    }
    /// Return the latest checkpoint as historical evidence, validating its
    /// immutable source snapshot rather than claiming that it is current.
    pub fn latest_recovery_checkpoint(
        &self,
        project: &str,
        task: &str,
    ) -> Result<Option<crate::recovery::RecoveryPackage>> {
        validate_id(project)?;
        validate_id(task)?;
        let c = self.connect()?;
        let row:Option<(i64,Vec<u8>,Vec<u8>)>=c.query_row("SELECT source_revision,payload,snapshot FROM recovery_checkpoints WHERE project_id=?1 AND task_id=?2 ORDER BY source_revision DESC LIMIT 1",params![project,task],|r|{
            let payload=r.get_ref(1)?.as_blob()?;let snapshot=r.get_ref(2)?.as_blob()?;
            if payload.len()>crate::recovery::MAX_PACKAGE_BYTES||snapshot.len() as u64>MAX_BYTES{return Err(rusqlite::Error::InvalidQuery);}
            Ok((r.get(0)?,payload.to_vec(),snapshot.to_vec()))
        }).optional()?;
        row.map(|(revision, payload, snapshot)| {
            let package = crate::recovery::RecoveryPackage::from_json(&payload)?;
            let p = decode_project(project, &snapshot)?;
            if package.task_id() != task
                || i64::try_from(package.project_revision()).ok() != Some(revision)
            {
                return Err(RescueError::Integrity);
            }
            package.validate_against(&p)?;
            Ok(package)
        })
        .transpose()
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
