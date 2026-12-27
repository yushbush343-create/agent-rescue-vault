//! Host-only enrollment history: metadata about local ephemeral actions, never
//! durable session authority or evidence of network connectivity. A write-ahead
//! uncertainty row precedes every enrolled operation. Missing/corrupt state
//! fails closed. Same-UID rollback of all private files is outside this guarantee.
use crate::{RescueError, Result, open_regular};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const MAX_ENROLLMENT_EVENTS: usize = 128;
const LOCK: &str = ".relay-enrollments.lock";
const KEY: &str = ".relay-enrollments-key";
const FILE_NAME: &str = ".relay-enrollments.json";
const MAX_FILE: usize = 32768;
fn invalid() -> RescueError {
    RescueError::Invalid("invalid private relay enrollment journal")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrollmentAction {
    Issue,
    Redeem,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrollmentObservation {
    Uncertain,
    LocalActionObserved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentRow {
    sequence: u64,
    action: EnrollmentAction,
    observation: EnrollmentObservation,
}
impl EnrollmentRow {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn action(&self) -> EnrollmentAction {
        self.action
    }
    pub fn observation(&self) -> EnrollmentObservation {
        self.observation
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    rows: Vec<EnrollmentRow>,
    mac: String,
}
#[derive(Clone)]
struct RootIdentity {
    path: PathBuf,
    dev: u64,
    ino: u64,
}
impl PartialEq for RootIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.dev == other.dev && self.ino == other.ino
    }
}
impl RootIdentity {
    fn capture(path: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
            {
                return Err(invalid());
            }
            let normalized: PathBuf = path.components().collect();
            let meta = fs::symlink_metadata(&normalized)?;
            if !meta.is_dir()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.mode() & 0o7777 != 0o700
            {
                return Err(invalid());
            }
            let canonical = fs::canonicalize(&normalized)?;
            let resolved = fs::symlink_metadata(&canonical)?;
            if meta.dev() != resolved.dev() || meta.ino() != resolved.ino() {
                return Err(invalid());
            }
            Ok(Self {
                path: canonical,
                dev: meta.dev(),
                ino: meta.ino(),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Err(invalid())
        }
    }
    fn mac(&self, key: &[u8; 32], rows: &[EnrollmentRow]) -> Result<String> {
        let mut h = blake3::Hasher::new_keyed(key);
        h.update(b"agent-rescue/relay-enrollment-journal/v1\0");
        let path = self.path.as_os_str().as_encoded_bytes();
        h.update(&(path.len() as u64).to_le_bytes());
        h.update(path);
        h.update(&self.dev.to_le_bytes());
        h.update(&self.ino.to_le_bytes());
        h.update(&serde_json::to_vec(rows)?);
        Ok(h.finalize().to_hex().to_string())
    }
}
fn private_file(file: &File) -> Result<()> {
    #[cfg(not(unix))]
    let _ = file;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        if m.uid() != unsafe { libc::geteuid() } || m.nlink() != 1 || m.mode() & 0o077 != 0 {
            return Err(invalid());
        }
    }
    Ok(())
}
fn open_existing(root: &Path, name: &str, write: bool) -> Result<Option<File>> {
    match open_regular(OpenOptions::new().read(true).write(write), &root.join(name)) {
        Ok(f) => {
            private_file(&f)?;
            Ok(Some(f))
        }
        Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn exists(root: &Path, name: &str) -> Result<bool> {
    match fs::symlink_metadata(root.join(name)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn state_exists(root: &Path) -> Result<bool> {
    Ok(exists(root, KEY)? || exists(root, FILE_NAME)?)
}
fn check_lock(root: &Path, lock: &File) -> Result<()> {
    #[cfg(not(unix))]
    let _ = root;
    private_file(lock)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let held = lock.metadata()?;
        let actual = fs::symlink_metadata(root.join(LOCK))?;
        if !actual.is_file() || actual.dev() != held.dev() || actual.ino() != held.ino() {
            return Err(invalid());
        }
    }
    Ok(())
}
fn lock(root: &Path, write: bool) -> Result<Option<File>> {
    let f = match open_existing(root, LOCK, write)? {
        Some(f) => f,
        None => {
            let present = state_exists(root)?;
            if let Some(f) = open_existing(root, LOCK, write)? {
                f
            } else if present {
                return Err(invalid());
            } else if !write {
                return Ok(None);
            } else {
                match open_regular(
                    OpenOptions::new().read(true).write(true).create_new(true),
                    &root.join(LOCK),
                ) {
                    Ok(f) => f,
                    Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        open_existing(root, LOCK, true)?.ok_or_else(invalid)?
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    };
    private_file(&f)?;
    if write {
        FileExt::lock_exclusive(&f)?;
    } else {
        FileExt::lock_shared(&f)?;
    }
    check_lock(root, &f)?;
    Ok(Some(f))
}
fn read(root: &Path, name: &str, limit: usize) -> Result<Option<Vec<u8>>> {
    let Some(file) = open_existing(root, name, false)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid());
    }
    Ok(Some(bytes))
}
fn load(identity: &RootIdentity) -> Result<(Option<[u8; 32]>, Vec<EnrollmentRow>)> {
    match (
        read(&identity.path, KEY, 32)?,
        read(&identity.path, FILE_NAME, MAX_FILE)?,
    ) {
        (None, None) => Ok((None, vec![])),
        (Some(key), Some(bytes)) => {
            let key: [u8; 32] = key.try_into().map_err(|_| invalid())?;
            let e: Envelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if e.version != 1
                || e.rows.is_empty()
                || e.rows.len() > MAX_ENROLLMENT_EVENTS
                || e.mac != identity.mac(&key, &e.rows)?
            {
                return Err(invalid());
            }
            for (i, r) in e.rows.iter().enumerate() {
                if r.sequence != i as u64 + 1 {
                    return Err(invalid());
                }
            }
            Ok((Some(key), e.rows))
        }
        _ => Err(invalid()),
    }
}
fn sync_root(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}
fn new_key(root: &Path) -> Result<[u8; 32]> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|_| invalid())?;
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    temp.write_all(&key)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(root.join(KEY))
        .map_err(|e| e.error)?;
    sync_root(root)?;
    Ok(key)
}

// Exact in-process reservation; neither Clone nor serializable. No authority
// can be reconstructed from public historical rows.
struct Reservation {
    identity: RootIdentity,
    row: EnrollmentRow,
    key_digest: blake3::Hash,
}

pub struct RelayEnrollmentJournal {
    identity: RootIdentity,
}
impl RelayEnrollmentJournal {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            identity: RootIdentity::capture(root.as_ref())?,
        })
    }
    fn current(&self) -> Result<()> {
        if RootIdentity::capture(&self.identity.path)? != self.identity {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn list(&self) -> Result<Vec<EnrollmentRow>> {
        self.current()?;
        let Some(lock) = lock(&self.identity.path, false)? else {
            self.current()?;
            return Ok(vec![]);
        };
        let (_, rows) = load(&self.identity)?;
        check_lock(&self.identity.path, &lock)?;
        self.current()?;
        Ok(rows)
    }
    /// Issue an ephemeral code only after durable uncertainty. A successful
    /// row observes local issuance, not receipt by a client.
    pub fn issue(
        &self,
        registry: &crate::relay_pairing::RelayPairingRegistry,
        project_id: &str,
        backend_digest: &str,
        ttl: std::time::Duration,
    ) -> Result<crate::relay_pairing::IssuedPairing> {
        let reservation = self.reserve(EnrollmentAction::Issue)?;
        let issued = registry
            .issue(project_id, backend_digest, ttl)
            .map_err(|_| invalid())?;
        if let Err(error) = self.finish(reservation) {
            let (_, cancellation) = issued.into_parts();
            let _ = registry.cancel(cancellation);
            return Err(error);
        }
        Ok(issued)
    }

    /// A local redemption is not proof of a connected device. On failure to
    /// persist its observation, revoke the undisclosed session capability.
    pub fn redeem(
        &self,
        registry: &crate::relay_pairing::RelayPairingRegistry,
        request: crate::relay_pairing_protocol::PairingRequest,
    ) -> Result<crate::relay_pairing::PairingRedemption> {
        let reservation = self.reserve(EnrollmentAction::Redeem)?;
        let redeemed = registry.redeem(request).map_err(|_| invalid())?;
        if let Err(error) = self.finish(reservation) {
            let _ = registry.discard_redemption(redeemed);
            return Err(error);
        }
        Ok(redeemed)
    }

    /// Cancellation is fail-safe even when storage is unavailable. In that
    /// case return the persistence error, never a fabricated durable receipt.
    pub fn cancel(
        &self,
        registry: &crate::relay_pairing::RelayPairingRegistry,
        handle: crate::relay_pairing::PairingCancellation,
    ) -> Result<()> {
        let reservation = self.reserve(EnrollmentAction::Cancel);
        registry.cancel(handle).map_err(|_| invalid())?;
        self.finish(reservation?)
    }

    fn reserve(&self, action: EnrollmentAction) -> Result<Reservation> {
        self.current()?;
        let lock = lock(&self.identity.path, true)?.ok_or_else(invalid)?;
        self.current()?;
        let (key, mut rows) = load(&self.identity)?;
        if rows.len() >= MAX_ENROLLMENT_EVENTS {
            return Err(invalid());
        }
        let key = match key {
            Some(k) => k,
            None => new_key(&self.identity.path)?,
        };
        let row = EnrollmentRow {
            sequence: rows.len() as u64 + 1,
            action,
            observation: EnrollmentObservation::Uncertain,
        };
        rows.push(row);
        self.save(&lock, &key, rows)?;
        Ok(Reservation {
            identity: self.identity.clone(),
            row,
            key_digest: blake3::hash(&key),
        })
    }
    fn finish(&self, reservation: Reservation) -> Result<()> {
        if reservation.identity != self.identity {
            return Err(invalid());
        }
        self.current()?;
        let lock = lock(&self.identity.path, true)?.ok_or_else(invalid)?;
        self.current()?;
        let (key, mut rows) = load(&self.identity)?;
        let key = key.ok_or_else(invalid)?;
        if blake3::hash(&key) != reservation.key_digest {
            return Err(invalid());
        }
        let index = usize::try_from(reservation.row.sequence - 1).map_err(|_| invalid())?;
        let row = rows.get_mut(index).ok_or_else(invalid)?;
        if *row != reservation.row || row.observation != EnrollmentObservation::Uncertain {
            return Err(invalid());
        }
        row.observation = EnrollmentObservation::LocalActionObserved;
        self.save(&lock, &key, rows)
    }
    fn save(&self, lock: &File, key: &[u8; 32], rows: Vec<EnrollmentRow>) -> Result<()> {
        let envelope = Envelope {
            version: 1,
            mac: self.identity.mac(key, &rows)?,
            rows,
        };
        let bytes = serde_json::to_vec(&envelope)?;
        if bytes.len() > MAX_FILE {
            return Err(invalid());
        }
        let mut temp = tempfile::NamedTempFile::new_in(&self.identity.path)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        check_lock(&self.identity.path, lock)?;
        self.current()?;
        temp.persist(self.identity.path.join(FILE_NAME))
            .map_err(|e| e.error)?;
        sync_root(&self.identity.path)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn private_temp() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    #[test]
    fn empty_read_never_initializes_and_interruption_remains_uncertain() {
        let dir = private_temp();
        let journal = RelayEnrollmentJournal::open(dir.path()).unwrap();
        assert!(journal.list().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let _ = journal.reserve(EnrollmentAction::Issue).unwrap();
        let reopened = RelayEnrollmentJournal::open(dir.path()).unwrap();
        assert_eq!(
            reopened.list().unwrap()[0].observation(),
            EnrollmentObservation::Uncertain
        );
        // No usable ticket/session can be read from metadata.
        let rows = reopened.list().unwrap();
        assert_eq!(rows[0].sequence(), 1);
        assert_eq!(rows[0].action(), EnrollmentAction::Issue);
    }

    #[test]
    fn distinct_concurrent_reservations_finalize_without_losing_history() {
        let dir = private_temp();
        let journal = RelayEnrollmentJournal::open(dir.path()).unwrap();
        std::thread::scope(|s| {
            let a = s.spawn(|| {
                let r = journal.reserve(EnrollmentAction::Issue).unwrap();
                journal.finish(r).unwrap();
            });
            let b = s.spawn(|| {
                let r = journal.reserve(EnrollmentAction::Cancel).unwrap();
                journal.finish(r).unwrap();
            });
            a.join().unwrap();
            b.join().unwrap();
        });
        let rows = journal.list().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|r| r.observation() == EnrollmentObservation::LocalActionObserved)
        );
        assert_eq!(rows[1].sequence(), 2);
        let bytes = fs::read(dir.path().join(FILE_NAME)).unwrap();
        let raw: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(raw.as_object().unwrap().len(), 3);
        for row in raw["rows"].as_array().unwrap() {
            assert_eq!(row.as_object().unwrap().len(), 3);
            assert!(row["sequence"].is_u64());
            assert!(row["action"].is_string());
            assert!(row["observation"].is_string());
        }
    }

    #[test]
    fn wrong_root_and_tampering_do_not_finalize_or_repair() {
        let a = private_temp();
        let b = private_temp();
        let j = RelayEnrollmentJournal::open(a.path()).unwrap();
        let k = RelayEnrollmentJournal::open(b.path()).unwrap();
        let r = j.reserve(EnrollmentAction::Redeem).unwrap();
        assert!(k.finish(r).is_err());
        assert!(k.list().unwrap().is_empty());
        let r = j.reserve(EnrollmentAction::Redeem).unwrap();
        let bytes = fs::read(a.path().join(FILE_NAME)).unwrap();
        let mutated = String::from_utf8(bytes)
            .unwrap()
            .replace("uncertain", "local_action_observed");
        fs::write(a.path().join(FILE_NAME), &mutated).unwrap();
        assert!(j.finish(r).is_err());
        assert!(j.list().is_err());
        assert!(j.reserve(EnrollmentAction::Issue).is_err());
        assert_eq!(
            fs::read_to_string(a.path().join(FILE_NAME)).unwrap(),
            mutated
        );
    }

    #[test]
    fn replay_and_missing_key_are_denied() {
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let r = j.reserve(EnrollmentAction::Cancel).unwrap();
        // Fabricated internal duplicate ticket simulates a replay bug; no public constructor.
        let duplicate = Reservation {
            identity: r.identity.clone(),
            row: r.row,
            key_digest: r.key_digest,
        };
        j.finish(r).unwrap();
        assert!(j.finish(duplicate).is_err());
        fs::remove_file(dir.path().join(KEY)).unwrap();
        assert!(j.list().is_err());
        assert!(j.reserve(EnrollmentAction::Issue).is_err());
        assert!(!dir.path().join(KEY).exists());
    }

    #[test]
    fn copied_history_and_reinitialized_key_cannot_authorize_old_ticket() {
        let a = private_temp();
        let b = private_temp();
        let j = RelayEnrollmentJournal::open(a.path()).unwrap();
        let old = j.reserve(EnrollmentAction::Issue).unwrap();
        for name in [LOCK, KEY, FILE_NAME] {
            fs::copy(a.path().join(name), b.path().join(name)).unwrap();
        }
        assert!(
            RelayEnrollmentJournal::open(b.path())
                .unwrap()
                .list()
                .is_err()
        );
        // Explicitly simulated hostile removal of all state is outside the
        // anti-rollback guarantee, but an old in-process ticket must not
        // finalize a newly reserved row with identical action/sequence.
        for name in [LOCK, KEY, FILE_NAME] {
            fs::remove_file(a.path().join(name)).unwrap();
        }
        let new = j.reserve(EnrollmentAction::Issue).unwrap();
        assert!(j.finish(old).is_err());
        j.finish(new).unwrap();
        assert_eq!(
            j.list().unwrap()[0].observation(),
            EnrollmentObservation::LocalActionObserved
        );
    }

    #[test]
    fn fixed_registry_wrappers_record_only_local_observations_and_restart_loses_authority() {
        use crate::relay_pairing::RelayPairingRegistry;
        use crate::relay_pairing_protocol::{PairingCode, PairingRequest};
        use crate::relay_session::{RelayScope, RelaySessionRegistry};
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let digest = "a".repeat(64);
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let project = "private-project-label";
        let (code, _) = j
            .issue(&registry, project, &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let req = |id: u64| {
            PairingRequest::new(
                project,
                &format!("{id:032x}"),
                &digest,
                PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
            )
            .unwrap()
        };
        let redeemed = j.redeem(&registry, req(1)).unwrap();
        let bearer = redeemed.into_bearer();
        assert!(
            sessions
                .validate_scope(&bearer, project, RelayScope::CatalogRead)
                .is_ok()
        );
        assert!(j.redeem(&registry, req(2)).is_err());
        let (_, cancel) = j
            .issue(&registry, project, &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        j.cancel(&registry, cancel).unwrap();
        let rows = j.list().unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[2].observation(), EnrollmentObservation::Uncertain);
        assert_eq!(rows[4].action(), EnrollmentAction::Cancel);
        let bytes = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        for secret in [project, &digest, transfer.as_str(), &format!("{:032x}", 1)] {
            assert!(!bytes.contains(secret));
        }
        drop(registry);
        drop(sessions);
        let restarted_sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let restarted = RelayPairingRegistry::new(&digest, restarted_sessions.clone()).unwrap();
        assert!(
            restarted_sessions
                .validate_scope(&bearer, project, RelayScope::CatalogRead)
                .is_err()
        );
        assert!(restarted.redeem(req(3)).is_err());
        assert_eq!(
            RelayEnrollmentJournal::open(dir.path())
                .unwrap()
                .list()
                .unwrap(),
            rows
        );
    }

    #[test]
    fn cancellation_still_burns_code_when_journal_unavailable() {
        use crate::{
            relay_pairing::RelayPairingRegistry, relay_pairing_protocol::PairingRequest,
            relay_session::RelaySessionRegistry,
        };
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let digest = "a".repeat(64);
        let registry =
            RelayPairingRegistry::new(&digest, Arc::new(RelaySessionRegistry::new().unwrap()))
                .unwrap();
        let (code, cancel) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        fs::remove_file(dir.path().join(KEY)).unwrap();
        assert!(j.cancel(&registry, cancel).is_err());
        let req = PairingRequest::new("project", &"1".repeat(32), &digest, code).unwrap();
        assert!(registry.redeem(req).is_err());
        assert!(j.list().is_err());
    }

    #[test]
    fn bounded_capacity_and_private_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        for _ in 0..MAX_ENROLLMENT_EVENTS {
            let _ = j.reserve(EnrollmentAction::Issue).unwrap();
        }
        assert!(j.reserve(EnrollmentAction::Issue).is_err());
        for name in [LOCK, KEY, FILE_NAME] {
            assert_eq!(
                fs::metadata(dir.path().join(name))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o077,
                0
            );
        }
        assert_eq!(j.list().unwrap().len(), MAX_ENROLLMENT_EVENTS);
        fs::set_permissions(
            dir.path().join(FILE_NAME),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert!(j.list().is_err());
    }
}
