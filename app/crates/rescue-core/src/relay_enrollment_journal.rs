//! Host-only enrollment history: metadata about local ephemeral actions, never
//! durable session authority or evidence of network connectivity. Write-ahead
//! uncertainty precedes code issuance and session mint. Redemption admission
//! spends an exact valid code before reserving storage; invalid/replayed/rate
//! limited requests never consume durable capacity. Failed storage spends the
//! admitted code without minting a session. Local cancellation/revocation
//! remain fail-safe even on busy, missing, corrupt or full storage; no durable
//! receipt is returned if recording fails. Same-UID rollback of all private
//! files is outside this guarantee.
use crate::{RescueError, Result, open_regular};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const MAX_ENROLLMENT_EVENTS: usize = 128;
const LOCK: &str = ".relay-enrollments.lock";
const KEY: &str = ".relay-enrollments-key";
const FILE_NAME: &str = ".relay-enrollments.json";
const MAX_FILE: usize = 32768;
/// Only lock contention is bounded; ordinary filesystem operations can still
/// be delayed by the operating system. Safety actions do not wait at all.
const LOCK_WAIT: Duration = Duration::from_millis(500);
const LOCK_POLL: Duration = Duration::from_millis(5);
fn invalid() -> RescueError {
    RescueError::Invalid("invalid private relay enrollment journal")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrollmentAction {
    Issue,
    Redeem,
    Cancel,
    Revoke,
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
fn lock(root: &Path, write: bool, nonblocking: bool) -> Result<Option<File>> {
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
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        let result = if write {
            FileExt::try_lock_exclusive(&f)
        } else {
            FileExt::try_lock_shared(&f)
        };
        match result {
            Ok(()) => {
                if !nonblocking && Instant::now() >= deadline {
                    return Err(invalid());
                }
                break;
            }
            Err(err)
                if !nonblocking
                    && err.raw_os_error() == fs2::lock_contended_error().raw_os_error() =>
            {
                let now = Instant::now();
                if now >= deadline {
                    return Err(invalid());
                }
                std::thread::sleep(LOCK_POLL.min(deadline.saturating_duration_since(now)));
            }
            Err(err) => return Err(err.into()),
        }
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
    #[cfg(test)]
    after_local_action: Option<Box<dyn Fn(EnrollmentAction) + Send + Sync>>,
    #[cfg(test)]
    after_claim: Option<Box<dyn Fn() + Send + Sync>>,
}
impl RelayEnrollmentJournal {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            identity: RootIdentity::capture(root.as_ref())?,
            #[cfg(test)]
            after_local_action: None,
            #[cfg(test)]
            after_claim: None,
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
        let Some(lock) = lock(&self.identity.path, false, false)? else {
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
        #[cfg(test)]
        if let Some(fault) = &self.after_local_action {
            fault(EnrollmentAction::Issue);
        }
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
        // Atomically spend only an exact, rate-admitted valid code before
        // touching durable capacity. If reserve fails, the claim dies here
        // and no session is minted or returned.
        let claim = registry
            .claim_redemption(request)
            .map_err(|_| RescueError::Invalid("local pairing redemption not confirmed"))?;
        #[cfg(test)]
        if let Some(hook) = &self.after_claim {
            hook();
        }
        let reservation = self.reserve(EnrollmentAction::Redeem)?;
        let redeemed = registry
            .mint_redemption(claim)
            .map_err(|_| RescueError::Invalid("local pairing redemption not confirmed"))?;
        #[cfg(test)]
        if let Some(fault) = &self.after_local_action {
            fault(EnrollmentAction::Redeem);
        }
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
        registry
            .cancel(handle)
            .map_err(|_| RescueError::Invalid("local pairing cancellation not confirmed"))?;
        reservation.and_then(|r| self.finish(r)).map_err(|_| {
            RescueError::Invalid("local pairing cancellation observed; durable audit unavailable")
        })
    }

    /// Revoke the exact already-delivered paired session. A missing, corrupt,
    /// full or busy journal cannot prevent actual local revocation. No
    /// successful durable receipt is returned if recording fails.
    pub fn revoke_session(
        &self,
        registry: &crate::relay_pairing::RelayPairingRegistry,
        handle: crate::relay_pairing::PairingSessionRevocation,
    ) -> Result<()> {
        let reservation = self.reserve(EnrollmentAction::Revoke);
        registry
            .revoke_session(handle)
            .map_err(|_| RescueError::Invalid("local paired session revocation not confirmed"))?;
        reservation.and_then(|r| self.finish(r)).map_err(|_| {
            RescueError::Invalid(
                "local paired session revocation observed; durable audit unavailable",
            )
        })
    }

    fn reserve(&self, action: EnrollmentAction) -> Result<Reservation> {
        self.current()?;
        let lock = lock(
            &self.identity.path,
            true,
            matches!(action, EnrollmentAction::Cancel | EnrollmentAction::Revoke),
        )?
        .ok_or_else(invalid)?;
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
        let lock = lock(
            &self.identity.path,
            true,
            matches!(
                reservation.row.action,
                EnrollmentAction::Cancel | EnrollmentAction::Revoke
            ),
        )?
        .ok_or_else(invalid)?;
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
                let r = journal.reserve(EnrollmentAction::Redeem).unwrap();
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
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[2].action(), EnrollmentAction::Issue);
        assert_eq!(rows[3].action(), EnrollmentAction::Cancel);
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
    fn issue_failure_after_success_burns_undisclosed_code() {
        use crate::relay_pairing::{MAX_PENDING_PAIRINGS, RelayPairingRegistry};
        use crate::relay_session::RelaySessionRegistry;
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let mut j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let root = dir.path().to_owned();
        j.after_local_action = Some(Box::new(move |action| {
            assert_eq!(action, EnrollmentAction::Issue);
            fs::remove_file(root.join(KEY)).unwrap();
        }));
        let digest = "a".repeat(64);
        let registry =
            RelayPairingRegistry::new(&digest, Arc::new(RelaySessionRegistry::new().unwrap()))
                .unwrap();
        assert!(
            j.issue(&registry, "project", &digest, Duration::from_secs(30))
                .is_err()
        );
        assert!(j.list().is_err());
        // All original pending slots remain usable: the undisclosed issue
        // has been removed, not left as a live unknown code.
        let issued = (0..MAX_PENDING_PAIRINGS)
            .map(|_| {
                registry
                    .issue("project", &digest, Duration::from_secs(30))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(issued.len(), MAX_PENDING_PAIRINGS);
        assert!(
            registry
                .issue("project", &digest, Duration::from_secs(30))
                .is_err()
        );
    }

    #[test]
    fn redeem_failure_after_success_and_root_replacement_revokes_undisclosed_session() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::PairingRequest,
            relay_session::{MAX_RELAY_SESSIONS, RelayScope, RelaySessionRegistry},
        };
        use std::{os::unix::fs::PermissionsExt, sync::Arc, time::Duration};
        let dir = private_temp();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let mut j = RelayEnrollmentJournal::open(&root).unwrap();
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let digest = "a".repeat(64);
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let moved = dir.path().join("old");
        let root2 = root.clone();
        let moved2 = moved.clone();
        j.after_local_action = Some(Box::new(move |action| {
            assert_eq!(action, EnrollmentAction::Redeem);
            fs::rename(&root2, &moved2).unwrap();
            fs::create_dir(&root2).unwrap();
            fs::set_permissions(&root2, fs::Permissions::from_mode(0o700)).unwrap();
        }));
        let request = PairingRequest::new("project", &"1".repeat(32), &digest, code).unwrap();
        assert!(j.redeem(&registry, request).is_err());
        assert!(j.list().is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        // The old root's write-ahead row was not falsely finalized.
        let old: Envelope =
            serde_json::from_slice(&fs::read(moved.join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(old.rows[1].observation(), EnrollmentObservation::Uncertain);
        assert_eq!(old.rows[1].action(), EnrollmentAction::Redeem);
        // Session registry capacity is completely available again, proving
        // successful local redemption was revoked on the failed audit.
        let held = (0..MAX_RELAY_SESSIONS)
            .map(|_| {
                sessions
                    .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(held.len(), MAX_RELAY_SESSIONS);
        assert!(
            sessions
                .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                .is_err()
        );
    }

    #[test]
    fn delivered_session_revocation_records_exact_action_and_no_authority() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::PairingRequest,
            relay_session::{RelayScope, RelaySessionRegistry},
        };
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let digest = "a".repeat(64);
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let (code, _) = j
            .issue(&registry, "project-label", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let request = PairingRequest::new("project-label", &"1".repeat(32), &digest, code).unwrap();
        let (bearer, revoke) = j.redeem(&registry, request).unwrap().into_parts();
        assert!(
            sessions
                .validate_scope(&bearer, "project-label", RelayScope::CatalogRead)
                .is_ok()
        );
        j.revoke_session(&registry, revoke).unwrap();
        assert!(
            sessions
                .validate_scope(&bearer, "project-label", RelayScope::CatalogRead)
                .is_err()
        );
        let rows = j.list().unwrap();
        assert_eq!(rows[2].action(), EnrollmentAction::Revoke);
        assert_eq!(
            rows[2].observation(),
            EnrollmentObservation::LocalActionObserved
        );
        let raw = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!raw.contains("project-label"));
        assert!(!raw.contains(&digest));
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["rows"][2].as_object().unwrap().len(), 3);
    }

    #[test]
    fn revocation_is_fail_safe_when_durable_lock_busy_key_missing_or_full() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::PairingRequest,
            relay_session::{RelayScope, RelaySessionRegistry},
        };
        use std::{sync::Arc, time::Duration};
        for failure in ["busy", "missing", "full"] {
            let dir = private_temp();
            let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
            let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
            let digest = "a".repeat(64);
            let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
            let (code, _) = j
                .issue(&registry, "project", &digest, Duration::from_secs(30))
                .unwrap()
                .into_parts();
            let request = PairingRequest::new("project", &"1".repeat(32), &digest, code).unwrap();
            let (bearer, revoke) = j.redeem(&registry, request).unwrap().into_parts();
            let guard = match failure {
                "busy" => lock(dir.path(), true, false).unwrap(),
                "missing" => {
                    fs::remove_file(dir.path().join(KEY)).unwrap();
                    None
                }
                "full" => {
                    for _ in 2..MAX_ENROLLMENT_EVENTS {
                        let _ = j.reserve(EnrollmentAction::Issue).unwrap();
                    }
                    None
                }
                _ => unreachable!(),
            };
            let err = j.revoke_session(&registry, revoke).unwrap_err();
            assert!(err.to_string().contains("durable audit unavailable"));
            assert!(
                sessions
                    .validate_scope(&bearer, "project", RelayScope::CatalogRead)
                    .is_err()
            );
            drop(guard);
            match failure {
                "busy" => assert_eq!(j.list().unwrap().len(), 2),
                "missing" => assert!(j.list().is_err()),
                "full" => assert_eq!(j.list().unwrap().len(), MAX_ENROLLMENT_EVENTS),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn unknown_and_rate_limited_redemptions_never_fill_durable_history() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::{PairingCode, PairingRequest},
            relay_session::RelaySessionRegistry,
        };
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let digest = "a".repeat(64);
        let registry =
            RelayPairingRegistry::new(&digest, Arc::new(RelaySessionRegistry::new().unwrap()))
                .unwrap();
        for id in 1..=MAX_ENROLLMENT_EVENTS + 20 {
            let request = PairingRequest::new(
                "project",
                &format!("{id:032x}"),
                &digest,
                PairingCode::from_transfer("f".repeat(32)).unwrap(),
            )
            .unwrap();
            assert!(j.redeem(&registry, request).is_err());
        }
        assert!(j.list().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        // Fresh trusted registry after restart is rate-independent; the
        // durable journal is still available to a legitimate operator.
        let fresh =
            RelayPairingRegistry::new(&digest, Arc::new(RelaySessionRegistry::new().unwrap()))
                .unwrap();
        let (code, _) = j
            .issue(&fresh, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let request = PairingRequest::new("project", &"1".repeat(32), &digest, code).unwrap();
        assert!(j.redeem(&fresh, request).is_ok());
        assert_eq!(j.list().unwrap().len(), 2);
    }

    #[test]
    fn concurrent_redeem_admits_one_code_and_one_durable_row() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::{PairingCode, PairingRequest},
            relay_session::RelaySessionRegistry,
        };
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let digest = "a".repeat(64);
        let registry =
            RelayPairingRegistry::new(&digest, Arc::new(RelaySessionRegistry::new().unwrap()))
                .unwrap();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let count = std::thread::scope(|scope| {
            let handles = (1..=8)
                .map(|id| {
                    let request = PairingRequest::new(
                        "project",
                        &format!("{id:032x}"),
                        &digest,
                        PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
                    )
                    .unwrap();
                    let journal = &j;
                    let registry = &registry;
                    scope.spawn(move || journal.redeem(registry, request).is_ok())
                })
                .collect::<Vec<_>>();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|successful| *successful)
                .count()
        });
        assert_eq!(count, 1);
        let rows = j.list().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].action(), EnrollmentAction::Redeem);
        assert_eq!(
            rows[1].observation(),
            EnrollmentObservation::LocalActionObserved
        );
    }

    #[test]
    fn valid_claim_is_spent_when_durable_reservation_fails_without_mint() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::{PairingCode, PairingRequest},
            relay_session::{MAX_RELAY_SESSIONS, RelayScope, RelaySessionRegistry},
        };
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let digest = "a".repeat(64);
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let request = |id: u64| {
            PairingRequest::new(
                "project",
                &format!("{id:032x}"),
                &digest,
                PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
            )
            .unwrap()
        };
        fs::remove_file(dir.path().join(KEY)).unwrap();
        assert!(j.redeem(&registry, request(1)).is_err());
        assert!(registry.redeem(request(2)).is_err());
        let live = (0..MAX_RELAY_SESSIONS)
            .map(|_| {
                sessions
                    .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(live.len(), MAX_RELAY_SESSIONS);
    }

    #[test]
    fn busy_enrollment_lock_returns_bounded_without_mint_and_spends_code() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::{PairingCode, PairingRequest},
            relay_session::{MAX_RELAY_SESSIONS, RelayScope, RelaySessionRegistry},
        };
        use std::{sync::Arc, time::Duration};
        let dir = private_temp();
        let j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let digest = "a".repeat(64);
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let request = |id: u64| {
            PairingRequest::new(
                "project",
                &format!("{id:032x}"),
                &digest,
                PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
            )
            .unwrap()
        };
        // Hold the OS-level file lock throughout the worker's attempted
        // redemption. Baseline waits indefinitely; bounded policy returns.
        let guard = lock(dir.path(), true, false).unwrap();
        std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let j = &j;
            let registry = &registry;
            let req = request(1);
            scope.spawn(move || {
                let _ = tx.send(j.redeem(registry, req).is_err());
            });
            let result = rx.recv_timeout(Duration::from_secs(2));
            drop(guard); // even a regression can unwind rather than hang
            assert!(result.unwrap());
        });
        assert_eq!(j.list().unwrap().len(), 1);
        assert!(registry.redeem(request(2)).is_err());
        let held = (0..MAX_RELAY_SESSIONS)
            .map(|_| {
                sessions
                    .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(held.len(), MAX_RELAY_SESSIONS);
    }

    #[test]
    fn valid_claim_expires_while_waiting_for_durable_lock_and_never_mints() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::{PairingCode, PairingRequest},
            relay_session::{MAX_RELAY_SESSIONS, RelayScope, RelaySessionRegistry},
        };
        use std::{
            sync::{Arc, Mutex, mpsc},
            time::{Duration, Instant},
        };
        let dir = private_temp();
        let mut j = RelayEnrollmentJournal::open(dir.path()).unwrap();
        let digest = "a".repeat(64);
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let clock = Arc::new(Mutex::new(Instant::now()));
        let c = clock.clone();
        let registry =
            RelayPairingRegistry::with_test_clock(&digest, sessions.clone(), move || {
                *c.lock().unwrap()
            })
            .unwrap();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(1))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let request = |id: u64| {
            PairingRequest::new(
                "project",
                &format!("{id:032x}"),
                &digest,
                PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
            )
            .unwrap()
        };
        let guard = lock(dir.path(), true, false).unwrap();
        let (claimed_tx, claimed_rx) = mpsc::sync_channel(1);
        j.after_claim = Some(Box::new(move || {
            claimed_tx.send(()).unwrap();
        }));
        std::thread::scope(|scope| {
            let (done_tx, done_rx) = mpsc::channel();
            let journal = &j;
            let registry = &registry;
            let req = request(1);
            scope.spawn(move || {
                let _ = done_tx.send(journal.redeem(registry, req).is_err());
            });
            claimed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(matches!(
                done_rx.recv_timeout(Duration::from_millis(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            *clock.lock().unwrap() += Duration::from_secs(1);
            drop(guard);
            assert!(done_rx.recv_timeout(Duration::from_secs(2)).unwrap());
        });
        let rows = j.list().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].action(), EnrollmentAction::Redeem);
        assert_eq!(rows[1].observation(), EnrollmentObservation::Uncertain);
        assert!(registry.redeem(request(2)).is_err());
        let held = (0..MAX_RELAY_SESSIONS)
            .map(|_| {
                sessions
                    .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(held.len(), MAX_RELAY_SESSIONS);
    }

    #[test]
    fn root_replaced_during_claim_lock_wait_never_mints_and_revocation_stays_fail_safe() {
        use crate::{
            relay_pairing::RelayPairingRegistry,
            relay_pairing_protocol::{PairingCode, PairingRequest},
            relay_session::{MAX_RELAY_SESSIONS, RelayScope, RelaySessionRegistry},
        };
        use std::{
            os::unix::fs::PermissionsExt,
            sync::{Arc, mpsc},
            time::Duration,
        };
        let dir = private_temp();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let mut j = RelayEnrollmentJournal::open(&root).unwrap();
        let digest = "a".repeat(64);
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let req = PairingRequest::new("project", &"1".repeat(32), &digest, code).unwrap();
        let (bearer, revoke) = j.redeem(&registry, req).unwrap().into_parts();
        let (code, _) = j
            .issue(&registry, "project", &digest, Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let request = |id: u64| {
            PairingRequest::new(
                "project",
                &format!("{id:032x}"),
                &digest,
                PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
            )
            .unwrap()
        };
        let guard = lock(&root, true, false).unwrap();
        let (claimed_tx, claimed_rx) = mpsc::sync_channel(1);
        j.after_claim = Some(Box::new(move || {
            claimed_tx.send(()).unwrap();
        }));
        let moved = dir.path().join("old");
        std::thread::scope(|scope| {
            let (done_tx, done_rx) = mpsc::channel();
            let journal = &j;
            let registry = &registry;
            let req = request(2);
            scope.spawn(move || {
                let _ = done_tx.send(journal.redeem(registry, req).is_err());
            });
            claimed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(matches!(
                done_rx.recv_timeout(Duration::from_millis(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            fs::rename(&root, &moved).unwrap();
            fs::create_dir(&root).unwrap();
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
            drop(guard);
            assert!(done_rx.recv_timeout(Duration::from_secs(2)).unwrap());
        });
        assert!(registry.redeem(request(3)).is_err());
        assert!(j.list().is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        // An already delivered exact session still revokes under the old
        // journal object, despite that journal no longer being usable.
        assert!(
            sessions
                .validate_scope(&bearer, "project", RelayScope::CatalogRead)
                .is_ok()
        );
        let err = j.revoke_session(&registry, revoke).unwrap_err();
        assert!(err.to_string().contains("durable audit unavailable"));
        assert!(
            sessions
                .validate_scope(&bearer, "project", RelayScope::CatalogRead)
                .is_err()
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let old: Envelope =
            serde_json::from_slice(&fs::read(moved.join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(old.rows.len(), 3);
        let held = (0..MAX_RELAY_SESSIONS)
            .map(|_| {
                sessions
                    .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(held.len(), MAX_RELAY_SESSIONS);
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
