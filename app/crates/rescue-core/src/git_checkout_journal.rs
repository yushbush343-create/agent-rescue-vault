//! Metadata-only local checkout dispatch reservation and fixed-root execution.
//! A lost authorization leaves a durable uncertain
//! attempt; destination IDs are never recycled within this journal.
//! The app-private root is trusted. This cannot detect rollback/deletion of
//! both the key and journal by an attacker controlling that root.
use crate::{
    RescueError, Result,
    checkout_private_root::PrivateCheckoutRoot,
    git_checkout_rehearsal::{
        ApprovedPrivateCheckout, CheckoutPublicationReadback, MAX_CHECKOUT_BYTES,
        MAX_CHECKOUT_NOTES, PrivateCheckoutPlan, VerifiedMaterializedPrivateCheckout,
    },
    open_regular,
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const SNAPSHOT: &str = ".checkout-attempts.json";
const KEY: &str = ".checkout-attempts-key";
const LOCK: &str = ".checkout-attempts.lock";
pub const MAX_CHECKOUT_ATTEMPTS: usize = 128;
const MAX_FILE: usize = 128 * 1024;

fn invalid() -> RescueError {
    RescueError::Invalid("invalid private checkout journal")
}
fn valid_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_leaf(value: &str) -> bool {
    value
        .strip_prefix("subset-")
        .is_some_and(|s| valid_hex(s, 32))
}
/// Generate an opaque, private destination leaf before preparing the plan.
/// This alone reserves nothing, and confers no filesystem permission.
pub fn generate_destination_id() -> Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| invalid())?;
    Ok(format!(
        "subset-{}",
        random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckoutPublication {
    Uncertain,
    ReportedPublishedDurabilityUnknown,
    ReportedPublishedDurabilityConfirmed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckoutReadbackStatus {
    NotObserved,
    ExactSubsetObserved,
    VerificationFailed,
}
/// Historical local metadata. A publication report and independent point-in-time
/// readback are distinct. Neither grants reusable authority nor proves causality.
/// Only the journal can read persisted records and validate their MAC.
/// ```compile_fail
/// let _: rescue_core::git_checkout_journal::CheckoutAttempt = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckoutAttempt {
    destination_id: String,
    digest: String,
    note_count: usize,
    byte_count: usize,
    publication: CheckoutPublication,
    readback: CheckoutReadbackStatus,
}
impl CheckoutAttempt {
    pub fn destination_id(&self) -> &str {
        &self.destination_id
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn note_count(&self) -> usize {
        self.note_count
    }
    pub fn byte_count(&self) -> usize {
        self.byte_count
    }
    pub fn publication(&self) -> CheckoutPublication {
        self.publication
    }
    pub fn readback(&self) -> CheckoutReadbackStatus {
        self.readback
    }
    fn validate(&self) -> Result<()> {
        if !valid_leaf(&self.destination_id)
            || !valid_hex(&self.digest, 64)
            || !(1..=MAX_CHECKOUT_NOTES).contains(&self.note_count)
            || !(1..=MAX_CHECKOUT_BYTES).contains(&self.byte_count)
            || ((self.publication == CheckoutPublication::Uncertain)
                != (self.readback == CheckoutReadbackStatus::NotObserved))
        {
            return Err(invalid());
        }
        Ok(())
    }
}
#[derive(PartialEq, Eq)]
struct RootIdentity {
    path: PathBuf,
    dev: u64,
    ino: u64,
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
                || meta.mode() & 0o077 != 0
                || meta.uid() != unsafe { libc::geteuid() }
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
    fn mac(&self, key: &[u8; 32], attempts: &[CheckoutAttempt]) -> Result<String> {
        let mut h = blake3::Hasher::new_keyed(key);
        h.update(b"agent-rescue/checkout-attempts/v1\0");
        let bytes = self.path.as_os_str().as_encoded_bytes();
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
        h.update(&self.dev.to_le_bytes());
        h.update(&self.ino.to_le_bytes());
        h.update(&serde_json::to_vec(attempts)?);
        Ok(h.finalize().to_hex().to_string())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    #[serde(deserialize_with = "deserialize_attempts")]
    attempts: Vec<CheckoutAttempt>,
    mac: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAttempt {
    destination_id: String,
    digest: String,
    note_count: usize,
    byte_count: usize,
    publication: CheckoutPublication,
    readback: CheckoutReadbackStatus,
}
fn deserialize_attempts<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<CheckoutAttempt>, D::Error> {
    Ok(Vec::<RawAttempt>::deserialize(d)?
        .into_iter()
        .map(|a| CheckoutAttempt {
            destination_id: a.destination_id,
            digest: a.digest,
            note_count: a.note_count,
            byte_count: a.byte_count,
            publication: a.publication,
            readback: a.readback,
        })
        .collect())
}
fn private_file(file: &File) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        if m.nlink() != 1 || m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
            return Err(invalid());
        }
    }
    Ok(())
}
fn read_file(root: &Path, name: &str, max: usize) -> Result<Option<Vec<u8>>> {
    let file = match open_regular(OpenOptions::new().read(true), &root.join(name)) {
        Ok(f) => f,
        Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    private_file(&file)?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(invalid());
    }
    Ok(Some(bytes))
}
fn sync_root(root: &Path) -> Result<()> {
    File::open(root)?.sync_all()?;
    Ok(())
}
fn save_new_key(root: &Path) -> Result<[u8; 32]> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|_| invalid())?;
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    file.write_all(&key)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(root.join(KEY))
        .map_err(|e| e.error)?;
    sync_root(root)?;
    Ok(key)
}
/// Opaque exact plan/root review; dropping it before begin writes nothing.
pub struct CheckoutPublicationReview {
    plan: PrivateCheckoutPlan,
    identity: RootIdentity,
}
impl CheckoutPublicationReview {
    pub fn plan(&self) -> &PrivateCheckoutPlan {
        &self.plan
    }
}
/// Opaque one-shot dispatch authority, consumed only by the fixed-root
/// facade. It cannot be reconstructed from persisted metadata.
pub struct CheckoutDispatchAuthorization {
    approved: ApprovedPrivateCheckout,
    identity: RootIdentity,
    attempt: CheckoutAttempt,
}
impl CheckoutDispatchAuthorization {
    pub fn attempt(&self) -> &CheckoutAttempt {
        &self.attempt
    }
}
/// Read bounded historical private checkout attempts without creating the
/// fixed parent, lock, journal or key. This is not a fresh observation of
/// any published subset: no manifest or copied note is accessed.
pub fn read_private_checkout_attempts(trusted_app_root: &Path) -> Result<Vec<CheckoutAttempt>> {
    let Some(root) = PrivateCheckoutRoot::open_existing(trusted_app_root)? else {
        return Ok(vec![]);
    };
    let path = root.verified_path()?;
    let identity = RootIdentity::capture(&path)?;
    let attempts = CheckoutJournal::new(&path).read_attempts(&identity)?;
    if RootIdentity::capture(&root.verified_path()?)? != identity {
        return Err(invalid());
    }
    Ok(attempts)
}

/// Explicit synchronous local execution. Invoke only after consent to the
/// retained exact digest and current session; callers should use a bounded
/// background worker. No network or arbitrary destination parent is accepted.
/// Errors after reservation are conservatively uncertain; never retry this
/// destination. An error during final journal sync is also uncertain even if
/// an authenticated terminal receipt is subsequently visible on disk.
pub fn execute_private_checkout(
    root: &PrivateCheckoutRoot,
    plan: PrivateCheckoutPlan,
    retained_digest: &str,
) -> Result<CheckoutAttempt> {
    let journal = CheckoutJournal::new(root.verified_path()?);
    let review = journal.prepare(plan)?;
    let authorization = journal.begin(review, retained_digest)?;
    execute_authorized(&journal, root, authorization, |approved, root| {
        approved.materialize_in_private_root(root)
    })
}

// Only private code can supply the publisher; no callers can inject a mock or
// submit a purported successful report into the journal.
fn execute_authorized(
    journal: &CheckoutJournal,
    root: &PrivateCheckoutRoot,
    authorization: CheckoutDispatchAuthorization,
    publish: impl FnOnce(
        ApprovedPrivateCheckout,
        &PrivateCheckoutRoot,
    ) -> std::io::Result<VerifiedMaterializedPrivateCheckout>,
) -> Result<CheckoutAttempt> {
    let CheckoutDispatchAuthorization {
        approved,
        identity,
        attempt,
    } = authorization;
    if RootIdentity::capture(&root.verified_path()?)? != identity {
        return Err(invalid());
    }
    // Verify the durable reservation still exists before invoking publisher.
    // Do not retain the journal lock during potentially lengthy file I/O.
    {
        let _lock = CheckoutJournal::lock(&identity.path)?;
        let (_, attempts) = CheckoutJournal::load(&identity)?;
        if !attempts.contains(&attempt)
            || RootIdentity::capture(&root.verified_path()?)? != identity
        {
            return Err(invalid());
        }
    }
    let result = publish(approved, root)?;
    if RootIdentity::capture(&root.verified_path()?)? != identity {
        return Err(invalid());
    }
    journal.record_outcome(&identity, &attempt, result)
}

pub struct CheckoutJournal {
    parent: PathBuf,
}
impl CheckoutJournal {
    pub fn new(parent: impl AsRef<Path>) -> Self {
        Self {
            parent: parent.as_ref().into(),
        }
    }
    pub fn prepare(&self, plan: PrivateCheckoutPlan) -> Result<CheckoutPublicationReview> {
        if !valid_leaf(plan.manifest().destination_id()) {
            return Err(invalid());
        }
        Ok(CheckoutPublicationReview {
            plan,
            identity: RootIdentity::capture(&self.parent)?,
        })
    }
    /// Caller must have separately verified UI review consent, page visits and
    /// current session. This consumes exact approval and persists uncertainty
    /// before returning any authority. No operation is dispatched.
    pub fn begin(
        &self,
        review: CheckoutPublicationReview,
        retained_digest: &str,
    ) -> Result<CheckoutDispatchAuthorization> {
        let attempt = CheckoutAttempt {
            destination_id: review.plan.manifest().destination_id().to_owned(),
            digest: review.plan.digest().to_owned(),
            note_count: review.plan.manifest().entries().len(),
            byte_count: review
                .plan
                .manifest()
                .entries()
                .iter()
                .map(|e| e.byte_count())
                .sum(),
            publication: CheckoutPublication::Uncertain,
            readback: CheckoutReadbackStatus::NotObserved,
        };
        let approved = review.plan.confirm(retained_digest)?;
        self.reserve(&review.identity, attempt.clone())?;
        Ok(CheckoutDispatchAuthorization {
            approved,
            identity: review.identity,
            attempt,
        })
    }
    fn existing_lock(root: &Path, writable: bool) -> Result<Option<File>> {
        match open_regular(
            OpenOptions::new().read(true).write(writable),
            &root.join(LOCK),
        ) {
            Ok(file) => Ok(Some(file)),
            Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn state_exists(root: &Path) -> Result<bool> {
        let present = |name: &str| match fs::symlink_metadata(root.join(name)) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(RescueError::Io(e)),
        };
        Ok(present(KEY)? || present(SNAPSHOT)?)
    }
    fn check_lock(root: &Path, lock: &File) -> Result<()> {
        private_file(lock)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let held = lock.metadata()?;
            let live = fs::symlink_metadata(root.join(LOCK))?;
            if !live.is_file() || held.dev() != live.dev() || held.ino() != live.ino() {
                return Err(invalid());
            }
        }
        Ok(())
    }
    fn lock(root: &Path) -> Result<File> {
        let f = match Self::existing_lock(root, true)? {
            Some(f) => f,
            None => {
                // Never repair a removed lock over an extant key or journal.
                // A first-use race may have created a genuine lock meanwhile.
                if Self::state_exists(root)? {
                    Self::existing_lock(root, true)?.ok_or_else(invalid)?
                } else {
                    match open_regular(
                        OpenOptions::new().read(true).write(true).create_new(true),
                        &root.join(LOCK),
                    ) {
                        Ok(f) => f,
                        Err(RescueError::Io(e))
                            if e.kind() == std::io::ErrorKind::AlreadyExists =>
                        {
                            Self::existing_lock(root, true)?.ok_or_else(invalid)?
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
        };
        private_file(&f)?;
        FileExt::lock_exclusive(&f)?;
        Self::check_lock(root, &f)?;
        Ok(f)
    }
    fn load(identity: &RootIdentity) -> Result<(Option<[u8; 32]>, Vec<CheckoutAttempt>)> {
        let key = read_file(&identity.path, KEY, 32)?;
        let bytes = read_file(&identity.path, SNAPSHOT, MAX_FILE)?;
        match (key, bytes) {
            (None, None) => Ok((None, vec![])),
            (Some(key), Some(bytes)) => {
                let key: [u8; 32] = key.try_into().map_err(|_| invalid())?;
                let s: Snapshot = serde_json::from_slice(&bytes)?;
                if s.version != 1
                    || s.attempts.is_empty()
                    || s.attempts.len() > MAX_CHECKOUT_ATTEMPTS
                    || !valid_hex(&s.mac, 64)
                    || s.mac != identity.mac(&key, &s.attempts)?
                {
                    return Err(invalid());
                }
                let mut leaves = std::collections::HashSet::new();
                for a in &s.attempts {
                    a.validate()?;
                    if !leaves.insert(&a.destination_id) {
                        return Err(invalid());
                    }
                }
                Ok((Some(key), s.attempts))
            }
            // Interrupted initialization or deleted key/state is uncertain.
            _ => Err(invalid()),
        }
    }
    /// Read history from an already selected private journal parent; this
    /// does not initialize its lock or other files. Native callers should
    /// prefer the fixed-root `read_private_checkout_attempts` API.
    pub fn attempts(&self) -> Result<Vec<CheckoutAttempt>> {
        let identity = RootIdentity::capture(&self.parent)?;
        self.read_attempts(&identity)
    }
    fn read_attempts(&self, identity: &RootIdentity) -> Result<Vec<CheckoutAttempt>> {
        let lock = match Self::existing_lock(&identity.path, false)? {
            Some(lock) => lock,
            None => {
                // A writer creates the lock before either state file.
                // Recheck lock after existence inspection to serialize a
                // concurrent first writer; never initialize missing state.
                let state_exists = Self::state_exists(&identity.path)?;
                match Self::existing_lock(&identity.path, false)? {
                    Some(lock) => lock,
                    None => {
                        if state_exists || RootIdentity::capture(&self.parent)? != *identity {
                            return Err(invalid());
                        }
                        return Ok(vec![]);
                    }
                }
            }
        };
        private_file(&lock)?;
        FileExt::lock_shared(&lock)?;
        let check_lock = || -> Result<()> {
            Self::check_lock(&identity.path, &lock)?;
            if RootIdentity::capture(&self.parent)? != *identity {
                return Err(invalid());
            }
            Ok(())
        };
        check_lock()?;
        let (_, attempts) = Self::load(identity)?;
        check_lock()?;
        Ok(attempts)
    }
    fn reserve(&self, identity: &RootIdentity, attempt: CheckoutAttempt) -> Result<()> {
        attempt.validate()?;
        if attempt.publication != CheckoutPublication::Uncertain
            || attempt.readback != CheckoutReadbackStatus::NotObserved
            || RootIdentity::capture(&self.parent)? != *identity
        {
            return Err(invalid());
        }
        let _lock = Self::lock(&identity.path)?;
        if RootIdentity::capture(&self.parent)? != *identity {
            return Err(invalid());
        }
        let (key, mut attempts) = Self::load(identity)?;
        if attempts.len() >= MAX_CHECKOUT_ATTEMPTS
            || attempts
                .iter()
                .any(|a| a.destination_id == attempt.destination_id || a.digest == attempt.digest)
        {
            return Err(invalid());
        }
        match fs::symlink_metadata(identity.path.join(&attempt.destination_id)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(invalid()),
        }
        let key = match key {
            Some(key) => key,
            None => save_new_key(&identity.path)?,
        };
        attempts.push(attempt);
        self.save(identity, &key, attempts)
    }

    fn record_outcome(
        &self,
        identity: &RootIdentity,
        expected: &CheckoutAttempt,
        result: VerifiedMaterializedPrivateCheckout,
    ) -> Result<CheckoutAttempt> {
        let manifest = result.manifest();
        let notes = manifest.entries().len();
        let bytes = manifest
            .entries()
            .iter()
            .map(|e| e.byte_count())
            .sum::<usize>();
        if manifest.destination_id() != expected.destination_id
            || result.review_digest() != expected.digest
            || notes != expected.note_count
            || bytes != expected.byte_count
        {
            return Err(invalid());
        }
        let mut outcome = expected.clone();
        outcome.publication = if result.durability_confirmed() {
            CheckoutPublication::ReportedPublishedDurabilityConfirmed
        } else {
            CheckoutPublication::ReportedPublishedDurabilityUnknown
        };
        outcome.readback = match result.readback() {
            CheckoutPublicationReadback::Verified(report) => {
                if report.verified_notes() != notes || report.verified_bytes() != bytes {
                    return Err(invalid());
                }
                CheckoutReadbackStatus::ExactSubsetObserved
            }
            CheckoutPublicationReadback::Unverified => CheckoutReadbackStatus::VerificationFailed,
        };
        let _lock = Self::lock(&identity.path)?;
        if RootIdentity::capture(&self.parent)? != *identity {
            return Err(invalid());
        }
        let (key, mut attempts) = Self::load(identity)?;
        let record = attempts
            .iter_mut()
            .find(|a| a.destination_id == expected.destination_id)
            .ok_or_else(invalid)?;
        if record != expected
            || expected.publication != CheckoutPublication::Uncertain
            || expected.readback != CheckoutReadbackStatus::NotObserved
        {
            return Err(invalid());
        }
        *record = outcome.clone();
        self.save(identity, &key.ok_or_else(invalid)?, attempts)?;
        Ok(outcome)
    }

    fn save(
        &self,
        identity: &RootIdentity,
        key: &[u8; 32],
        attempts: Vec<CheckoutAttempt>,
    ) -> Result<()> {
        let snapshot = Snapshot {
            version: 1,
            mac: identity.mac(key, &attempts)?,
            attempts,
        };
        let bytes = serde_json::to_vec(&snapshot)?;
        if bytes.len() > MAX_FILE {
            return Err(invalid());
        }
        let mut file = tempfile::NamedTempFile::new_in(&identity.path)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        if RootIdentity::capture(&self.parent)? != *identity {
            return Err(invalid());
        }
        file.persist(identity.path.join(SNAPSHOT))
            .map_err(|e| e.error)?;
        sync_root(&identity.path)
    }
}
#[cfg(all(test, unix))]
fn make_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn attempt(leaf: String) -> CheckoutAttempt {
        CheckoutAttempt {
            destination_id: leaf,
            digest: "1".repeat(64),
            note_count: 1,
            byte_count: 20,
            publication: CheckoutPublication::Uncertain,
            readback: CheckoutReadbackStatus::NotObserved,
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn fixture_plan(leaf: &str) -> PrivateCheckoutPlan {
        use crate::{
            git_checkout_rehearsal::{CheckoutSelection, prepare_private_checkout},
            git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
            git_public_snapshot::VerifiedPublicGitSnapshot,
        };
        let ad = include_bytes!("../tests/fixtures/upload-pack/shallow-advertisement.bin");
        let response = include_bytes!("../tests/fixtures/upload-pack/shallow-response.bin");
        let request = prepare_shallow_branch_fetch(ad, "main").unwrap();
        let pack = decode_fetch_pack(
            &request,
            &verify_fetch_envelope(&request, response).unwrap(),
        )
        .unwrap();
        let oid = pack.wanted_commit().to_owned();
        let snapshot = VerifiedPublicGitSnapshot::from_local_snapshot(
            pack,
            "fixture-owner",
            "fixture-repo",
            "main",
            &oid,
        )
        .unwrap();
        let note = &snapshot.snapshot().markdown()[0];
        prepare_private_checkout(
            &snapshot,
            &oid,
            leaf,
            &[CheckoutSelection {
                path: note.path(),
                blob_id: note.object_id(),
            }],
        )
        .unwrap()
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn worker_error_keeps_write_ahead_uncertain_and_cannot_retry() {
        let trusted = tempfile::tempdir().unwrap();
        make_private(trusted.path());
        let root = PrivateCheckoutRoot::prepare(trusted.path()).unwrap();
        let path = root.verified_path().unwrap();
        let journal = CheckoutJournal::new(&path);
        let leaf = generate_destination_id().unwrap();
        let plan = fixture_plan(&leaf);
        let digest = plan.digest().to_owned();
        let authorization = journal
            .begin(journal.prepare(plan).unwrap(), &digest)
            .unwrap();
        let called = std::cell::Cell::new(0);
        let result = execute_authorized(&journal, &root, authorization, |_, _| {
            called.set(called.get() + 1);
            assert_eq!(
                journal.attempts().unwrap()[0].publication(),
                CheckoutPublication::Uncertain
            );
            Err(std::io::Error::other("simulated worker failure"))
        });
        assert!(result.is_err());
        assert_eq!(called.get(), 1);
        assert_eq!(
            journal.attempts().unwrap()[0].publication(),
            CheckoutPublication::Uncertain
        );
        assert!(!path.join(&leaf).exists());
        assert!(execute_private_checkout(&root, fixture_plan(&leaf), &digest).is_err());
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn sealed_result_for_other_review_is_not_recorded() {
        let trusted = tempfile::tempdir().unwrap();
        make_private(trusted.path());
        let root = PrivateCheckoutRoot::prepare(trusted.path()).unwrap();
        let journal = CheckoutJournal::new(root.verified_path().unwrap());
        let leaf = generate_destination_id().unwrap();
        let plan = fixture_plan(&leaf);
        let digest = plan.digest().to_owned();
        let authorization = journal
            .begin(journal.prepare(plan).unwrap(), &digest)
            .unwrap();
        let other = fixture_plan(&generate_destination_id().unwrap());
        let other_digest = other.digest().to_owned();
        let unrelated = other.confirm(&other_digest).unwrap();
        assert!(
            execute_authorized(&journal, &root, authorization, |_, root| unrelated
                .materialize_in_private_root(root))
            .is_err()
        );
        let records = journal.attempts().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].publication(), CheckoutPublication::Uncertain);
        assert_eq!(records[0].readback(), CheckoutReadbackStatus::NotObserved);
    }

    #[test]
    fn concurrent_reservation_is_durable_and_never_reuses_leaf() {
        let root = tempfile::tempdir().unwrap();
        make_private(root.path());
        let journal = CheckoutJournal::new(root.path());
        let identity = RootIdentity::capture(root.path()).unwrap();
        let leaf = generate_destination_id().unwrap();
        let result = std::thread::scope(|s| {
            let jobs = (0..6)
                .map(|_| s.spawn(|| journal.reserve(&identity, attempt(leaf.clone())).is_ok()))
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .filter(|x| *x)
                .count()
        });
        assert_eq!(result, 1);
        let reopened = CheckoutJournal::new(root.path());
        let records = reopened.attempts().unwrap();
        assert_eq!(records, vec![attempt(leaf.clone())]);
        assert!(reopened.reserve(&identity, attempt(leaf)).is_err());
    }

    #[test]
    fn existing_leaf_and_full_retention_never_overwrite_or_evict() {
        let root = tempfile::tempdir().unwrap();
        make_private(root.path());
        let journal = CheckoutJournal::new(root.path());
        let identity = RootIdentity::capture(root.path()).unwrap();
        let leaf = generate_destination_id().unwrap();
        fs::write(root.path().join(&leaf), b"existing").unwrap();
        assert!(journal.reserve(&identity, attempt(leaf.clone())).is_err());
        assert_eq!(fs::read(root.path().join(&leaf)).unwrap(), b"existing");
        assert!(!root.path().join(KEY).exists());
        for i in 0..MAX_CHECKOUT_ATTEMPTS {
            let mut record = attempt(generate_destination_id().unwrap());
            record.digest = format!("{i:064x}");
            journal.reserve(&identity, record).unwrap();
        }
        let before = fs::read(root.path().join(SNAPSHOT)).unwrap();
        assert!(
            journal
                .reserve(&identity, attempt(generate_destination_id().unwrap()))
                .is_err()
        );
        assert_eq!(journal.attempts().unwrap().len(), MAX_CHECKOUT_ATTEMPTS);
        assert_eq!(fs::read(root.path().join(SNAPSHOT)).unwrap(), before);
    }
    #[test]
    fn tampered_or_missing_state_with_existing_key_fails_closed() {
        let root = tempfile::tempdir().unwrap();
        make_private(root.path());
        let journal = CheckoutJournal::new(root.path());
        let identity = RootIdentity::capture(root.path()).unwrap();
        journal
            .reserve(&identity, attempt(generate_destination_id().unwrap()))
            .unwrap();
        let file = root.path().join(SNAPSHOT);
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        value["attempts"][0]["byte_count"] = 21.into();
        fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(journal.attempts().is_err());
        fs::remove_file(&file).unwrap();
        assert!(journal.attempts().is_err());
        assert!(
            journal
                .reserve(&identity, attempt(generate_destination_id().unwrap()))
                .is_err()
        );
    }
}

#[cfg(all(test, unix))]
mod root_tests {
    use super::*;
    #[test]
    fn copied_journal_and_key_cannot_validate_under_different_private_root() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        make_private(a.path());
        make_private(b.path());
        let journal = CheckoutJournal::new(a.path());
        let identity = RootIdentity::capture(a.path()).unwrap();
        let leaf = generate_destination_id().unwrap();
        let attempt = CheckoutAttempt {
            destination_id: leaf,
            digest: "2".repeat(64),
            note_count: 1,
            byte_count: 1,
            publication: CheckoutPublication::Uncertain,
            readback: CheckoutReadbackStatus::NotObserved,
        };
        journal.reserve(&identity, attempt).unwrap();
        fs::copy(a.path().join(KEY), b.path().join(KEY)).unwrap();
        fs::copy(a.path().join(SNAPSHOT), b.path().join(SNAPSHOT)).unwrap();
        assert!(CheckoutJournal::new(b.path()).attempts().is_err());
    }
}
