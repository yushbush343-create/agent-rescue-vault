//! Host-only durable metadata for one-time relay attempts. A persisted
//! Uncertain row is written before any possible dispatch, and never implies
//! that a provider request was sent, accepted or charged. W1 exposes no
//! worker or terminal success transition. The trusted private root and MAC
//! cannot prevent a hostile same-UID actor rolling back/deleting both files.
use crate::{
    RescueError, Result, open_regular,
    relay_protocol::catalog_review_digest,
    relay_session::{ConsumedRelayGrant, RelayScope},
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const MAX_RELAY_ATTEMPTS: usize = 128;
const LOCK: &str = ".relay-attempts.lock";
const KEY: &str = ".relay-attempts-key";
const FILE_NAME: &str = ".relay-attempts.json";
const MAX_FILE: usize = 128 * 1024;
fn invalid() -> RescueError {
    RescueError::Invalid("invalid private relay attempt journal")
}
fn hex(value: &str, n: usize) -> bool {
    value.len() == n
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayAttemptOperation {
    Catalog,
    Text,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayAttemptState {
    Uncertain,
}
/// Historical metadata, never a reusable dispatch capability.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayAttempt {
    data: AttemptData,
}
impl std::fmt::Debug for RelayAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayAttempt")
            .field("sequence", &self.sequence())
            .field("operation", &self.operation())
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}
impl RelayAttempt {
    pub fn sequence(&self) -> u64 {
        self.data.sequence
    }
    pub fn request_id(&self) -> &str {
        &self.data.binding.request_id
    }
    pub fn review_digest(&self) -> &str {
        &self.data.binding.review_digest
    }
    pub fn operation(&self) -> RelayAttemptOperation {
        self.data.binding.operation
    }
    pub fn state(&self) -> RelayAttemptState {
        self.data.state
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptBinding {
    request_id: String,
    review_digest: String,
    operation: RelayAttemptOperation,
}
impl AttemptBinding {
    fn validate(&self) -> Result<()> {
        if !hex(&self.request_id, 32)
            || self.request_id.bytes().all(|b| b == b'0')
            || !hex(&self.review_digest, 64)
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn from_grant(grant: &ConsumedRelayGrant) -> Result<Self> {
        let (operation, review_digest) = match grant.scope() {
            RelayScope::CatalogRead => {
                if grant.review_digest().is_some() {
                    return Err(invalid());
                }
                (
                    RelayAttemptOperation::Catalog,
                    catalog_review_digest(grant.project_id(), grant.request_id())
                        .map_err(|_| invalid())?,
                )
            }
            RelayScope::TextApproval => (
                RelayAttemptOperation::Text,
                grant.review_digest().ok_or_else(invalid)?.to_owned(),
            ),
        };
        let binding = Self {
            request_id: grant.request_id().to_owned(),
            review_digest,
            operation,
        };
        binding.validate()?;
        Ok(binding)
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptData {
    sequence: u64,
    binding: AttemptBinding,
    state: RelayAttemptState,
}
impl AttemptData {
    fn validate(&self) -> Result<()> {
        if self.sequence == 0 {
            return Err(invalid());
        }
        self.binding.validate()
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    attempts: Vec<AttemptData>,
    mac: String,
}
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
    fn mac(&self, key: &[u8; 32], attempts: &[AttemptData]) -> Result<String> {
        let mut h = blake3::Hasher::new_keyed(key);
        h.update(b"agent-rescue/relay-attempt-journal/v1\0");
        let path = self.path.as_os_str().as_encoded_bytes();
        h.update(&(path.len() as u64).to_le_bytes());
        h.update(path);
        h.update(&self.dev.to_le_bytes());
        h.update(&self.ino.to_le_bytes());
        h.update(&serde_json::to_vec(attempts)?);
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
fn load(identity: &RootIdentity) -> Result<(Option<[u8; 32]>, Vec<AttemptData>)> {
    match (
        read(&identity.path, KEY, 32)?,
        read(&identity.path, FILE_NAME, MAX_FILE)?,
    ) {
        (None, None) => Ok((None, vec![])),
        (Some(key), Some(bytes)) => {
            let key: [u8; 32] = key.try_into().map_err(|_| invalid())?;
            let e: Envelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if e.version != 1
                || e.attempts.is_empty()
                || e.attempts.len() > MAX_RELAY_ATTEMPTS
                || e.mac != identity.mac(&key, &e.attempts)?
            {
                return Err(invalid());
            }
            let mut ids = std::collections::HashSet::new();
            for (i, r) in e.attempts.iter().enumerate() {
                r.validate()?;
                if r.sequence != i as u64 + 1 || !ids.insert(&r.binding.request_id) {
                    return Err(invalid());
                }
            }
            Ok((Some(key), e.attempts))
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
/// A consumed session grant retained with the exact durable uncertainty
/// reservation. There is no public way to extract or execute this authority
/// in W1 and it cannot be reconstructed from persisted records.
pub struct RelayDispatchAuthorization {
    _grant: ConsumedRelayGrant,
    _identity: RootIdentity,
    attempt: RelayAttempt,
}
impl RelayDispatchAuthorization {
    pub fn attempt(&self) -> &RelayAttempt {
        &self.attempt
    }
}
/// Existing owner-only Unix root. Listing never initializes lock, key or
/// journal. Unsupported platforms fail closed instead of weakening identity.
pub struct RelayAttemptJournal {
    root: PathBuf,
}
impl RelayAttemptJournal {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    pub fn list(&self) -> Result<Vec<RelayAttempt>> {
        let identity = RootIdentity::capture(&self.root)?;
        let Some(lock) = lock(&identity.path, false)? else {
            if RootIdentity::capture(&self.root)? != identity {
                return Err(invalid());
            }
            return Ok(vec![]);
        };
        let (_, records) = load(&identity)?;
        check_lock(&identity.path, &lock)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        Ok(records
            .into_iter()
            .map(|data| RelayAttempt { data })
            .collect())
    }
    /// Consumes the sealed exact session grant and persists uncertainty
    /// before returning one opaque authority. Any error forbids dispatch.
    /// The ID remains spent even if the worker is never called.
    pub fn reserve(&self, grant: ConsumedRelayGrant) -> Result<RelayDispatchAuthorization> {
        let binding = AttemptBinding::from_grant(&grant)?;
        let (identity, attempt) = self.reserve_binding(binding)?;
        Ok(RelayDispatchAuthorization {
            _grant: grant,
            _identity: identity,
            attempt,
        })
    }
    fn reserve_binding(&self, binding: AttemptBinding) -> Result<(RootIdentity, RelayAttempt)> {
        binding.validate()?;
        let identity = RootIdentity::capture(&self.root)?;
        let lock = lock(&identity.path, true)?.ok_or_else(invalid)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        let (key, mut attempts) = load(&identity)?;
        if attempts.len() >= MAX_RELAY_ATTEMPTS
            || attempts
                .iter()
                .any(|a| a.binding.request_id == binding.request_id)
        {
            return Err(invalid());
        }
        let data = AttemptData {
            sequence: attempts.len() as u64 + 1,
            binding,
            state: RelayAttemptState::Uncertain,
        };
        attempts.push(data.clone());
        let key = match key {
            Some(k) => k,
            None => new_key(&identity.path)?,
        };
        let envelope = Envelope {
            version: 1,
            mac: identity.mac(&key, &attempts)?,
            attempts,
        };
        let bytes = serde_json::to_vec(&envelope)?;
        if bytes.len() > MAX_FILE {
            return Err(invalid());
        }
        let mut temp = tempfile::NamedTempFile::new_in(&identity.path)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        check_lock(&identity.path, &lock)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        temp.persist(identity.path.join(FILE_NAME))
            .map_err(|e| e.error)?;
        sync_root(&identity.path)?;
        Ok((identity, RelayAttempt { data }))
    }
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn private_temp() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }
    fn binding(id: u64) -> AttemptBinding {
        AttemptBinding {
            request_id: format!("{id:032x}"),
            review_digest: "1".repeat(64),
            operation: RelayAttemptOperation::Text,
        }
    }
    #[test]
    fn empty_history_never_initializes_and_duplicate_concurrent_reservation_denied() {
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        assert!(store.list().unwrap().is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let successes = std::thread::scope(|s| {
            let jobs = (0..8)
                .map(|_| s.spawn(|| store.reserve_binding(binding(1)).is_ok()))
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|t| t.join().unwrap())
                .filter(|x| *x)
                .count()
        });
        assert_eq!(successes, 1);
        let reopened = RelayAttemptJournal::new(dir.path());
        let records = reopened.list().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].state(), RelayAttemptState::Uncertain);
        assert_eq!(records[0].request_id(), binding(1).request_id);
        assert!(reopened.reserve_binding(binding(1)).is_err());
    }
}

#[cfg(all(test, unix))]
mod grant_tests {
    use super::*;
    use crate::relay_session::RelaySessionRegistry;
    use std::time::Duration;
    fn private_temp() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }
    #[test]
    fn exact_consumed_catalog_and_text_grants_persist_only_scope_digest_metadata() {
        let dir = private_temp();
        let registry = RelaySessionRegistry::new().unwrap();
        let project = "private-project-label";
        let request = "1".repeat(32);
        let bearer = registry
            .issue(project, RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        let grant = registry
            .consume_catalog(&bearer, project, &request)
            .unwrap();
        let store = RelayAttemptJournal::new(dir.path());
        let auth = store.reserve(grant).unwrap();
        assert_eq!(auth.attempt().operation(), RelayAttemptOperation::Catalog);
        assert_eq!(
            auth.attempt().review_digest(),
            catalog_review_digest(project, &request).unwrap()
        );
        drop(auth);
        let bearer = registry
            .issue(project, RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let digest = "a".repeat(64);
        registry
            .approve_text(&bearer, project, &request, &digest)
            .unwrap();
        assert!(
            store
                .reserve(
                    registry
                        .consume_text(&bearer, project, &request, &digest)
                        .unwrap()
                )
                .is_err()
        );
        let second = "2".repeat(32);
        registry
            .approve_text(&bearer, project, &second, &digest)
            .unwrap();
        let auth = store
            .reserve(
                registry
                    .consume_text(&bearer, project, &second, &digest)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(auth.attempt().operation(), RelayAttemptOperation::Text);
        assert_eq!(auth.attempt().review_digest(), digest);
        drop(auth);
        let records = RelayAttemptJournal::new(dir.path()).list().unwrap();
        assert_eq!(records.len(), 2);
        assert!(
            records
                .iter()
                .all(|r| r.state() == RelayAttemptState::Uncertain)
        );
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!text.contains(project));
        let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
        for record in schema["attempts"].as_array().unwrap() {
            assert_eq!(record.as_object().unwrap().len(), 3);
            assert_eq!(record["binding"].as_object().unwrap().len(), 3);
        }
    }
    #[test]
    fn bounded_capacity_tampering_lock_loss_and_wrong_root_never_repair() {
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        let binding = |id: u64| AttemptBinding {
            request_id: format!("{id:032x}"),
            review_digest: "a".repeat(64),
            operation: RelayAttemptOperation::Text,
        };
        assert!(store.reserve_binding(binding(0)).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        for id in 1..=MAX_RELAY_ATTEMPTS {
            store.reserve_binding(binding(id as u64)).unwrap();
        }
        let path = dir.path().join(FILE_NAME);
        let original = fs::read(&path).unwrap();
        assert!(store.reserve_binding(binding(1000)).is_err());
        assert_eq!(original, fs::read(&path).unwrap());
        let other = private_temp();
        for name in [KEY, FILE_NAME, LOCK] {
            fs::copy(dir.path().join(name), other.path().join(name)).unwrap();
        }
        assert!(RelayAttemptJournal::new(other.path()).list().is_err());
        let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
        value["attempts"][0]["binding"]["review_digest"] = "b".repeat(64).into();
        let tampered = serde_json::to_vec(&value).unwrap();
        fs::write(&path, &tampered).unwrap();
        assert!(store.list().is_err());
        assert!(store.reserve_binding(binding(1000)).is_err());
        assert_eq!(fs::read(&path).unwrap(), tampered);
        fs::write(&path, &original).unwrap();
        let key = fs::read(dir.path().join(KEY)).unwrap();
        fs::remove_file(dir.path().join(KEY)).unwrap();
        assert!(store.list().is_err());
        assert!(store.reserve_binding(binding(1000)).is_err());
        assert!(!dir.path().join(KEY).exists());
        fs::copy(other.path().join(KEY), dir.path().join(KEY)).unwrap();
        assert_eq!(fs::read(dir.path().join(KEY)).unwrap(), key);
        fs::remove_file(dir.path().join(LOCK)).unwrap();
        assert!(store.list().is_err());
        assert!(store.reserve_binding(binding(1000)).is_err());
        assert!(!dir.path().join(LOCK).exists());
        assert_eq!(original, fs::read(&path).unwrap());
    }
    #[test]
    fn private_mode_and_partial_state_fail_without_creation() {
        use std::os::unix::fs::PermissionsExt;
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(store.list().is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.path().join(KEY), [0u8; 32]).unwrap();
        assert!(store.list().is_err());
        assert!(!dir.path().join(LOCK).exists());
    }
}
