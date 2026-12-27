//! Host-only durable metadata for one-time relay attempts. A persisted
//! Uncertain row is written before any possible dispatch, and never implies
//! that a provider request was sent, accepted or charged. Production mock
//! finalization accepts only sealed local mock proof. Provider reservations
//! persist keyed opaque tags; terminal provider proof is minted only inside
//! the exact consuming adapter invocation, never from a caller supplied outcome.
//! The issuing session registry atomically revalidates and spends invocation
//! authority after durable reservation checks; later revocation cannot undo
//! an invocation already admitted.
//! The trusted private root and MAC cannot prevent a hostile same-UID actor
//! rolling back/deleting both files.
use crate::{
    RescueError, Result, open_regular,
    provider_openai_host::{
        AuthorizedOpenAiText, OpenAiResponseError, OpenAiTextOutcome, OpenAiTextStatus,
        execute_openai_text,
    },
    relay_mock_backend::RelayMockCompletion,
    relay_protocol::{RelayMockTextStatus, catalog_review_digest},
    relay_session::{ConsumedRelayGrant, RelayScope, RelaySessionRegistry},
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
    /// Separately sealed paid-provider intent; not a mock operation.
    ProviderText,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayAttemptState {
    Uncertain,
    /// The isolated deterministic mock ran; never a provider completion.
    MockCompleted,
    /// Reserved provider dispatch; no claim that a request was sent.
    ProviderUncertain,
    /// Exact provider observation; not billing, usage or availability evidence.
    ProviderObservedCompleted,
    ProviderObservedIncomplete,
    ProviderObservedRejected,
}
/// Bounded historical counts only: no per-request scope or usage metadata.
/// Uncertain does not imply a request was sent; MockCompleted never denotes
/// actual provider work. This is not an availability or billing observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayAttemptSummary {
    uncertain: usize,
    mock_completed: usize,
    provider_uncertain: usize,
    provider_observed: usize,
}
impl RelayAttemptSummary {
    pub fn uncertain_count(&self) -> usize {
        self.uncertain
    }
    pub fn mock_completed_count(&self) -> usize {
        self.mock_completed
    }
    pub fn provider_uncertain_count(&self) -> usize {
        self.provider_uncertain
    }
    pub fn provider_observed_count(&self) -> usize {
        self.provider_observed
    }
    pub fn total_count(&self) -> usize {
        self.uncertain + self.mock_completed + self.provider_uncertain + self.provider_observed
    }
    pub fn remaining_capacity(&self) -> usize {
        MAX_RELAY_ATTEMPTS - self.total_count()
    }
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
    /// Mock request ID; provider attempts expose only an opaque replay tag.
    pub fn request_id(&self) -> &str {
        &self.data.binding.request_id
    }
    /// Mock review digest; provider attempts expose only a combined binding tag.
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
    fn replay_tag(&self, key: &[u8; 32]) -> String {
        if self.operation == RelayAttemptOperation::ProviderText {
            self.request_id.clone()
        } else {
            provider_request_tag(&self.request_id, key)
        }
    }
    fn from_provider(relay: Self, provider_digest: &str, key: &[u8; 32]) -> Result<Self> {
        if relay.operation != RelayAttemptOperation::Text || !hex(provider_digest, 64) {
            return Err(invalid());
        }
        let mut hash = blake3::Hasher::new_keyed(key);
        hash.update(b"agent-rescue/relay-provider-binding/v1\0");
        hash.update(relay.review_digest.as_bytes());
        hash.update(provider_digest.as_bytes());
        Ok(Self {
            request_id: provider_request_tag(&relay.request_id, key),
            review_digest: hash.finalize().to_hex().to_string(),
            operation: RelayAttemptOperation::ProviderText,
        })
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
fn provider_request_tag(id: &str, key: &[u8; 32]) -> String {
    let mut hash = blake3::Hasher::new_keyed(key);
    hash.update(b"agent-rescue/relay-provider-replay/v1\0");
    hash.update(id.as_bytes());
    hash.finalize().to_hex()[..32].to_owned()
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
        self.binding.validate()?;
        let provider = self.binding.operation == RelayAttemptOperation::ProviderText;
        let provider_state = matches!(
            self.state,
            RelayAttemptState::ProviderUncertain
                | RelayAttemptState::ProviderObservedCompleted
                | RelayAttemptState::ProviderObservedIncomplete
                | RelayAttemptState::ProviderObservedRejected
        );
        if provider != provider_state {
            return Err(invalid());
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    attempts: Vec<AttemptData>,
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
/// Bound lock contention independently of socket deadlines. Filesystem
/// operations themselves can still block at the OS boundary.
fn acquire_bounded(file: &File, write: bool) -> Result<()> {
    use std::time::{Duration, Instant};
    const LOCK_WAIT: Duration = Duration::from_millis(500);
    const LOCK_POLL: Duration = Duration::from_millis(10);
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        let result = if write {
            FileExt::try_lock_exclusive(file)
        } else {
            FileExt::try_lock_shared(file)
        };
        match result {
            Ok(()) => {
                if Instant::now() >= deadline {
                    return Err(invalid());
                }
                return Ok(());
            }
            Err(err) if err.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                let now = Instant::now();
                if now >= deadline {
                    return Err(invalid());
                }
                std::thread::sleep(LOCK_POLL.min(deadline.saturating_duration_since(now)));
            }
            Err(err) => return Err(err.into()),
        }
    }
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
    acquire_bounded(&f, write)?;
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
                if r.sequence != i as u64 + 1 || !ids.insert(r.binding.replay_tag(&key)) {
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
/// reservation. No public way to extract or execute this authority; the
/// private mock router can consume it only once, never reconstruct from disk.
pub struct RelayDispatchAuthorization {
    grant: ConsumedRelayGrant,
    identity: RootIdentity,
    attempt: RelayAttempt,
    provider_digest: Option<String>,
}
impl RelayDispatchAuthorization {
    pub fn attempt(&self) -> &RelayAttempt {
        &self.attempt
    }
}
/// Private sealed proof minted inside the exact consuming adapter invocation.
/// No crate-wide constructor accepts a caller-provided outcome.
struct ProviderVerifiedOutcome {
    identity: RootIdentity,
    attempt: AttemptData,
    status: OpenAiTextStatus,
}
#[cfg(test)]
impl ProviderVerifiedOutcome {
    fn fixture(auth: &RelayDispatchAuthorization, status: OpenAiTextStatus) -> Self {
        Self {
            identity: auth.identity.clone(),
            attempt: auth.attempt.data.clone(),
            status,
        }
    }
}
/// Verified metadata only, never a provider response, usage or billing claim.
/// An uncertain outcome means the attempt remains spent; no retry follows.
pub struct ProviderDispatchObservation {
    attempt: RelayAttempt,
}
impl ProviderDispatchObservation {
    pub fn state(&self) -> RelayAttemptState {
        self.attempt.state()
    }
    pub fn attempt(&self) -> &RelayAttempt {
        &self.attempt
    }
}
/// Existing owner-only Unix root. Listing never initializes lock, key or
/// journal. Unsupported platforms fail closed instead of weakening identity.
pub struct RelayAttemptJournal {
    root: PathBuf,
    bound: Option<RootIdentity>,
}
impl RelayAttemptJournal {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
            bound: None,
        }
    }
    /// Exact private root authority for the lifespan of a local backend.
    /// No persistent initialization occurs here.
    pub(crate) fn open_bound(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_owned();
        let identity = RootIdentity::capture(&root)?;
        Ok(Self {
            root,
            bound: Some(identity),
        })
    }
    fn current_identity(&self) -> Result<RootIdentity> {
        let identity = RootIdentity::capture(&self.root)?;
        if self.bound.as_ref().is_some_and(|bound| bound != &identity) {
            return Err(invalid());
        }
        Ok(identity)
    }
    pub fn list(&self) -> Result<Vec<RelayAttempt>> {
        let identity = self.current_identity()?;
        let Some(lock) = lock(&identity.path, false)? else {
            if self.current_identity()? != identity {
                return Err(invalid());
            }
            return Ok(vec![]);
        };
        let (_, records) = load(&identity)?;
        check_lock(&identity.path, &lock)?;
        if self.current_identity()? != identity {
            return Err(invalid());
        }
        Ok(records
            .into_iter()
            .map(|data| RelayAttempt { data })
            .collect())
    }
    /// Read the same validated bounded journal without exposing request IDs,
    /// digests or any actual provider evidence. No state is initialized.
    pub fn summary(&self) -> Result<RelayAttemptSummary> {
        let mut counts = RelayAttemptSummary {
            uncertain: 0,
            mock_completed: 0,
            provider_uncertain: 0,
            provider_observed: 0,
        };
        for attempt in self.list()? {
            match attempt.state() {
                RelayAttemptState::Uncertain => counts.uncertain += 1,
                RelayAttemptState::MockCompleted => counts.mock_completed += 1,
                RelayAttemptState::ProviderUncertain => counts.provider_uncertain += 1,
                RelayAttemptState::ProviderObservedCompleted
                | RelayAttemptState::ProviderObservedIncomplete
                | RelayAttemptState::ProviderObservedRejected => counts.provider_observed += 1,
            }
        }
        Ok(counts)
    }
    /// Consumes the sealed exact session grant and persists uncertainty
    /// before returning one opaque authority. Any error forbids dispatch.
    /// The ID remains spent even if the worker is never called.
    pub fn reserve(&self, grant: ConsumedRelayGrant) -> Result<RelayDispatchAuthorization> {
        let binding = AttemptBinding::from_grant(&grant)?;
        let (identity, attempt) = self.reserve_binding(binding)?;
        Ok(RelayDispatchAuthorization {
            grant,
            identity,
            attempt,
            provider_digest: None,
        })
    }
    /// Consumes a separately confirmed exact provider review and relay grant.
    /// Only opaque domain-separated binding tags are persisted.
    pub(crate) fn reserve_provider(
        &self,
        grant: ConsumedRelayGrant,
        provider_digest: &str,
    ) -> Result<RelayDispatchAuthorization> {
        let binding = AttemptBinding::from_grant(&grant)?;
        if binding.operation != RelayAttemptOperation::Text || !hex(provider_digest, 64) {
            return Err(invalid());
        }
        let (identity, attempt) = self.reserve_binding_mode(binding, Some(provider_digest))?;
        Ok(RelayDispatchAuthorization {
            grant,
            identity,
            attempt,
            provider_digest: Some(provider_digest.to_owned()),
        })
    }
    /// Recheck exact write-ahead uncertainty before mock or provider work.
    /// This read-only check does not create or repair a lost journal/lock.
    pub(crate) fn check_reserved(&self, authorization: &RelayDispatchAuthorization) -> Result<()> {
        let identity = &authorization.identity;
        let lock = self.lock_authorized(authorization, false)?;
        let (key, attempts) = load(identity)?;
        if key.is_none() || !attempts.contains(&authorization.attempt.data) {
            return Err(invalid());
        }
        check_lock(&identity.path, &lock)?;
        if self.current_identity()? != *identity {
            return Err(invalid());
        }
        Ok(())
    }

    /// Consume one opaque dispatch authority and exact sealed local mock proof.
    /// No wire response or caller-supplied status can perform this transition.
    /// Failure leaves the reservation spent; never retry or claim provider
    /// success. A final journal sync failure may already have published a
    /// terminal mock receipt; errors remain conservative.
    pub(crate) fn finish_mock(
        &self,
        authorization: RelayDispatchAuthorization,
        proof: &RelayMockCompletion,
    ) -> Result<RelayAttempt> {
        let expected = &authorization.attempt.data;
        if authorization.provider_digest.is_some()
            || proof.request_id() != expected.binding.request_id
            || proof.review_digest() != expected.binding.review_digest
            || proof.operation() != expected.binding.operation
            || proof.status() != RelayMockTextStatus::MockCompleted
        {
            return Err(invalid());
        }
        let lock = self.lock_authorized(&authorization, true)?;
        let identity = &authorization.identity;
        let (key, mut attempts) = load(identity)?;
        let record = attempts
            .iter_mut()
            .find(|r| r.sequence == expected.sequence)
            .ok_or_else(invalid)?;
        if record != expected {
            return Err(invalid());
        }
        record.state = RelayAttemptState::MockCompleted;
        let updated = record.clone();
        self.save(identity, &lock, &key.ok_or_else(invalid)?, attempts)?;
        Ok(RelayAttempt { data: updated })
    }
    /// Consume exact durable authority and exact independently authorized
    /// adapter input. The fixed adapter is invoked at most once within this
    /// private boundary; no externally supplied observation or callback.
    pub(crate) fn execute_provider(
        &self,
        auth: RelayDispatchAuthorization,
        grant: AuthorizedOpenAiText,
        deadline: std::time::Instant,
        sessions: &RelaySessionRegistry,
    ) -> Result<ProviderDispatchObservation> {
        self.execute_provider_with(auth, grant, deadline, sessions, execute_openai_text)
    }

    #[cfg(test)]
    pub(crate) fn execute_provider_fixture(
        &self,
        auth: RelayDispatchAuthorization,
        grant: AuthorizedOpenAiText,
        status: OpenAiTextStatus,
        deadline: std::time::Instant,
        sessions: &RelaySessionRegistry,
    ) -> Result<ProviderDispatchObservation> {
        self.execute_provider_with(auth, grant, deadline, sessions, |grant| {
            crate::provider_openai_host::execute_openai_text_fixture(grant, status)
        })
    }

    // Only this module owns the invoking seam. Production always uses the
    // fixed host HTTPS adapter; tests can model corruption during dispatch.
    fn execute_provider_with(
        &self,
        auth: RelayDispatchAuthorization,
        grant: AuthorizedOpenAiText,
        deadline: std::time::Instant,
        sessions: &RelaySessionRegistry,
        invoke: impl FnOnce(
            AuthorizedOpenAiText,
        ) -> std::result::Result<OpenAiTextOutcome, OpenAiResponseError>,
    ) -> Result<ProviderDispatchObservation> {
        if auth.provider_digest.as_deref() != Some(grant.review_digest())
            || auth.attempt.state() != RelayAttemptState::ProviderUncertain
        {
            return Err(invalid());
        }
        self.check_reserved(&auth)?;
        // The reservation check may wait on another process's lock. The
        // retained operator deadline must still be valid immediately before
        // the irreversible adapter invocation.
        if std::time::Instant::now() >= deadline {
            return Err(invalid());
        }
        // Revalidate only the sealed consumed grant against its issuing
        // registry. The mutex transition is the one-shot invocation boundary;
        // revocation before it denies dispatch, afterwards cannot undo it.
        sessions
            .begin_provider_invocation(&auth.grant)
            .map_err(|_| invalid())?;
        // Registry access may also wait. Never invoke after the retained
        // operator deadline, even if the one-shot boundary was already spent.
        if std::time::Instant::now() >= deadline {
            return Err(invalid());
        }
        let outcome = invoke(grant);
        let status = match outcome {
            Ok(outcome) if auth.provider_digest.as_deref() == Some(outcome.review_digest()) => {
                outcome.status()
            }
            _ => OpenAiTextStatus::Unknown,
        };
        // Raw response/model/text/usage never leave this scope, are never
        // serialized or included in journal diagnostics.
        if status == OpenAiTextStatus::Unknown {
            self.check_reserved(&auth)?;
            return Ok(ProviderDispatchObservation {
                attempt: auth.attempt,
            });
        }
        let proof = ProviderVerifiedOutcome {
            identity: auth.identity.clone(),
            attempt: auth.attempt.data.clone(),
            status,
        };
        let attempt = self.finish_provider(auth, proof)?;
        Ok(ProviderDispatchObservation { attempt })
    }

    /// Metadata-only transition requiring a sealed proof tied to the exact
    /// root and reserved attempt. Unknown transport outcomes remain uncertain.
    /// Only the private consuming adapter boundary may issue the proof.
    fn finish_provider(
        &self,
        authorization: RelayDispatchAuthorization,
        proof: ProviderVerifiedOutcome,
    ) -> Result<RelayAttempt> {
        let expected = &authorization.attempt.data;
        if authorization.provider_digest.is_none()
            || proof.identity != authorization.identity
            || &proof.attempt != expected
            || expected.state != RelayAttemptState::ProviderUncertain
        {
            return Err(invalid());
        }
        let state = match proof.status {
            OpenAiTextStatus::Completed => RelayAttemptState::ProviderObservedCompleted,
            OpenAiTextStatus::Incomplete => RelayAttemptState::ProviderObservedIncomplete,
            OpenAiTextStatus::Rejected => RelayAttemptState::ProviderObservedRejected,
            OpenAiTextStatus::Unknown => return Err(invalid()),
        };
        let lock = self.lock_authorized(&authorization, true)?;
        let identity = &authorization.identity;
        let (key, mut attempts) = load(identity)?;
        let record = attempts
            .iter_mut()
            .find(|r| r.sequence == expected.sequence)
            .ok_or_else(invalid)?;
        if record != expected {
            return Err(invalid());
        }
        record.state = state;
        let updated = record.clone();
        self.save(identity, &lock, &key.ok_or_else(invalid)?, attempts)?;
        Ok(RelayAttempt { data: updated })
    }
    fn lock_authorized(
        &self,
        authorization: &RelayDispatchAuthorization,
        write: bool,
    ) -> Result<File> {
        let identity = &authorization.identity;
        let state = if authorization.provider_digest.is_some() {
            RelayAttemptState::ProviderUncertain
        } else {
            RelayAttemptState::Uncertain
        };
        if self.current_identity()? != *identity || authorization.attempt.data.state != state {
            return Err(invalid());
        }
        // A previously reserved request must not recreate a deleted lock or
        // key, even if the entire previous journal vanished.
        let lock = open_existing(&identity.path, LOCK, write)?.ok_or_else(invalid)?;
        acquire_bounded(&lock, write)?;
        check_lock(&identity.path, &lock)?;
        if self.current_identity()? != *identity {
            return Err(invalid());
        }
        let raw = AttemptBinding::from_grant(&authorization.grant)?;
        let binding = match authorization.provider_digest.as_deref() {
            Some(digest) => {
                let key = load(identity)?.0.ok_or_else(invalid)?;
                AttemptBinding::from_provider(raw, digest, &key)?
            }
            None => raw,
        };
        if binding != authorization.attempt.data.binding {
            return Err(invalid());
        }
        Ok(lock)
    }
    fn reserve_binding(&self, binding: AttemptBinding) -> Result<(RootIdentity, RelayAttempt)> {
        self.reserve_binding_mode(binding, None)
    }
    fn reserve_binding_mode(
        &self,
        binding: AttemptBinding,
        provider_digest: Option<&str>,
    ) -> Result<(RootIdentity, RelayAttempt)> {
        binding.validate()?;
        let identity = self.current_identity()?;
        let lock = lock(&identity.path, true)?.ok_or_else(invalid)?;
        if self.current_identity()? != identity {
            return Err(invalid());
        }
        let (key, mut attempts) = load(&identity)?;
        if attempts.len() >= MAX_RELAY_ATTEMPTS {
            return Err(invalid());
        }
        let key = match key {
            Some(k) => k,
            None => new_key(&identity.path)?,
        };
        let binding = match provider_digest {
            Some(digest) => AttemptBinding::from_provider(binding, digest, &key)?,
            None => binding,
        };
        if attempts
            .iter()
            .any(|a| a.binding.replay_tag(&key) == binding.replay_tag(&key))
        {
            return Err(invalid());
        }
        let state = if binding.operation == RelayAttemptOperation::ProviderText {
            RelayAttemptState::ProviderUncertain
        } else {
            RelayAttemptState::Uncertain
        };
        let data = AttemptData {
            sequence: attempts.len() as u64 + 1,
            binding,
            state,
        };
        attempts.push(data.clone());
        self.save(&identity, &lock, &key, attempts)?;
        Ok((identity, RelayAttempt { data }))
    }
    fn save(
        &self,
        identity: &RootIdentity,
        lock: &File,
        key: &[u8; 32],
        attempts: Vec<AttemptData>,
    ) -> Result<()> {
        let envelope = Envelope {
            version: 1,
            mac: identity.mac(key, &attempts)?,
            attempts,
        };
        let bytes = serde_json::to_vec(&envelope)?;
        if bytes.len() > MAX_FILE {
            return Err(invalid());
        }
        let mut temp = tempfile::NamedTempFile::new_in(&identity.path)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        check_lock(&identity.path, lock)?;
        if self.current_identity()? != *identity {
            return Err(invalid());
        }
        temp.persist(identity.path.join(FILE_NAME))
            .map_err(|e| e.error)?;
        sync_root(&identity.path)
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
    fn contended_attempt_lock_does_not_hold_local_operator_loop_indefinitely() {
        use std::sync::mpsc;
        use std::time::Duration;
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        store.reserve_binding(binding(1)).unwrap();
        let held = open_existing(dir.path(), LOCK, true).unwrap().unwrap();
        FileExt::lock_exclusive(&held).unwrap();
        let (read_result, write_result) = std::thread::scope(|scope| {
            let (r_tx, r_rx) = mpsc::channel();
            let (w_tx, w_rx) = mpsc::channel();
            let store = &store;
            scope.spawn(move || {
                let _ = r_tx.send(store.list().is_err());
            });
            scope.spawn(move || {
                let _ = w_tx.send(store.reserve_binding(binding(2)).is_err());
            });
            let read = r_rx.recv_timeout(Duration::from_secs(2));
            let write = w_rx.recv_timeout(Duration::from_secs(2));
            drop(held);
            (read, write)
        });
        assert_eq!(read_result, Ok(true));
        assert_eq!(write_result, Ok(true));
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.reserve_binding(binding(2)).is_ok());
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
    fn bound_journal_detects_replaced_root_before_reservation_and_writes_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = private_temp();
        let path = dir.path().join("journal");
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let journal = RelayAttemptJournal::open_bound(&path).unwrap();
        let registry = RelaySessionRegistry::new().unwrap();
        let id = "1".repeat(32);
        let bearer = registry
            .issue("project", RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        let grant = registry.consume_catalog(&bearer, "project", &id).unwrap();
        let old = dir.path().join("old");
        fs::rename(&path, &old).unwrap();
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(journal.reserve(grant).is_err());
        assert!(journal.summary().is_err());
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&old).unwrap().count(), 0);
    }

    #[test]
    fn aggregate_is_historical_read_only_across_mock_backend_restart() {
        use crate::{
            provider_usage_receipt::ProviderUsageReceiptStore,
            relay_mock_backend::MockRelayBackend,
            relay_protocol::{RelayCatalogRequest, RelayCatalogStatus, RelayRequest},
        };
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let summary = journal.summary().unwrap();
        assert_eq!(summary.total_count(), 0);
        assert_eq!(summary.remaining_capacity(), MAX_RELAY_ATTEMPTS);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let project = "fixture-project";
        let done = "1".repeat(32);
        let bearer = backend
            .issue_session(project, RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        let response = backend
            .handle(
                &bearer,
                RelayRequest::Catalog(RelayCatalogRequest::new(project, &done).unwrap()),
            )
            .unwrap();
        assert_eq!(
            response.catalog_status(),
            Some(RelayCatalogStatus::MockOnly)
        );
        let registry = RelaySessionRegistry::new().unwrap();
        let pending = "2".repeat(32);
        let bearer2 = registry
            .issue(project, RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        drop(
            journal
                .reserve(
                    registry
                        .consume_catalog(&bearer2, project, &pending)
                        .unwrap(),
                )
                .unwrap(),
        );
        drop(backend);
        drop(registry);
        let names = [LOCK, KEY, FILE_NAME];
        let before = names.map(|name| {
            let path = dir.path().join(name);
            (
                fs::read(&path).unwrap(),
                fs::metadata(path).unwrap().modified().unwrap(),
            )
        });
        let reopened = MockRelayBackend::new(dir.path()).unwrap();
        let summary = RelayAttemptJournal::new(dir.path()).summary().unwrap();
        assert_eq!(summary.uncertain_count(), 1);
        assert_eq!(summary.mock_completed_count(), 1);
        assert_eq!(summary.total_count(), 2);
        assert_eq!(summary.remaining_capacity(), MAX_RELAY_ATTEMPTS - 2);
        assert!(!format!("{summary:?}").contains(&done));
        assert!(!format!("{summary:?}").contains(project));
        assert!(
            ProviderUsageReceiptStore::new(dir.path())
                .list()
                .unwrap()
                .is_empty()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        let after = names.map(|name| {
            let path = dir.path().join(name);
            (
                fs::read(&path).unwrap(),
                fs::metadata(path).unwrap().modified().unwrap(),
            )
        });
        assert_eq!(before, after);
        let fresh = reopened
            .issue_session(project, RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        for id in [&done, &pending] {
            assert!(
                reopened
                    .handle(
                        &fresh,
                        RelayRequest::Catalog(RelayCatalogRequest::new(project, id).unwrap())
                    )
                    .is_err()
            );
        }
        assert_eq!(journal.summary().unwrap(), summary);
    }

    #[test]
    fn reservation_rechecks_exact_current_state_in_same_root() {
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let id = "1".repeat(32);
        let bearer = registry
            .issue("project", RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        let auth = store
            .reserve(registry.consume_catalog(&bearer, "project", &id).unwrap())
            .unwrap();
        store.check_reserved(&auth).unwrap();
        let other = private_temp();
        assert!(
            RelayAttemptJournal::new(other.path())
                .check_reserved(&auth)
                .is_err()
        );
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
        fs::remove_file(dir.path().join(KEY)).unwrap();
        assert!(store.check_reserved(&auth).is_err());
        assert!(!dir.path().join(KEY).exists());
    }

    #[test]
    fn matching_sealed_mock_completion_reopens_without_provider_claim() {
        use crate::relay_mock_backend::fixture_mock_completion;
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let id = "1".repeat(32);
        let bearer = registry
            .issue("project", RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        let auth = store
            .reserve(registry.consume_catalog(&bearer, "project", &id).unwrap())
            .unwrap();
        let digest = auth.attempt().review_digest().to_owned();
        let proof = fixture_mock_completion(&id, &digest, RelayAttemptOperation::Catalog);
        store.check_reserved(&auth).unwrap();
        let receipt = store.finish_mock(auth, &proof).unwrap();
        assert_eq!(receipt.state(), RelayAttemptState::MockCompleted);
        assert_eq!(receipt.review_digest(), digest);
        assert_eq!(
            RelayAttemptJournal::new(dir.path()).list().unwrap(),
            vec![receipt]
        );
        let another = registry
            .issue("project", RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        assert!(
            store
                .reserve(registry.consume_catalog(&another, "project", &id).unwrap())
                .is_err()
        );
        let stored = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(
            !stored.contains("project") && !stored.contains("usage") && !stored.contains("model")
        );
        assert!(stored.contains("mock_completed"));
    }

    #[test]
    fn concurrent_distinct_mock_completions_preserve_each_reservation() {
        use crate::relay_mock_backend::fixture_mock_completion;
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let bearer = registry
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let digest = "a".repeat(64);
        let auths = (1..=8)
            .map(|i| {
                let id = format!("{i:032x}");
                registry
                    .approve_text(&bearer, "project", &id, &digest)
                    .unwrap();
                store
                    .reserve(
                        registry
                            .consume_text(&bearer, "project", &id, &digest)
                            .unwrap(),
                    )
                    .unwrap()
            })
            .collect::<Vec<_>>();
        std::thread::scope(|s| {
            let jobs = auths
                .into_iter()
                .map(|auth| {
                    let store = &store;
                    s.spawn(move || {
                        let proof = fixture_mock_completion(
                            auth.attempt().request_id(),
                            auth.attempt().review_digest(),
                            RelayAttemptOperation::Text,
                        );
                        store.check_reserved(&auth).unwrap();
                        store.finish_mock(auth, &proof).unwrap()
                    })
                })
                .collect::<Vec<_>>();
            assert!(
                jobs.into_iter()
                    .all(|j| j.join().unwrap().state() == RelayAttemptState::MockCompleted)
            );
        });
        let records = store.list().unwrap();
        assert_eq!(records.len(), 8);
        assert!(
            records
                .iter()
                .enumerate()
                .all(|(i, r)| r.sequence() == i as u64 + 1
                    && r.state() == RelayAttemptState::MockCompleted)
        );
    }

    #[test]
    fn mismatched_proof_and_lost_state_never_finalize_or_allow_retry() {
        use crate::relay_mock_backend::fixture_mock_completion;
        let dir = private_temp();
        let store = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let bearer = registry
            .issue("project", RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        for (i, mismatch) in [(1, "id"), (2, "digest"), (3, "operation")] {
            let id = format!("{i:032x}");
            let auth = store
                .reserve(registry.consume_catalog(&bearer, "project", &id).unwrap())
                .unwrap();
            let digest = auth.attempt().review_digest().to_owned();
            let other_id = "f".repeat(32);
            let other_digest = "f".repeat(64);
            let proof = fixture_mock_completion(
                if mismatch == "id" { &other_id } else { &id },
                if mismatch == "digest" {
                    &other_digest
                } else {
                    &digest
                },
                if mismatch == "operation" {
                    RelayAttemptOperation::Text
                } else {
                    RelayAttemptOperation::Catalog
                },
            );
            let before = fs::read(dir.path().join(FILE_NAME)).unwrap();
            assert!(store.finish_mock(auth, &proof).is_err());
            assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), before);
        }
        assert!(
            store
                .list()
                .unwrap()
                .iter()
                .all(|r| r.state() == RelayAttemptState::Uncertain)
        );
        let id = "4".repeat(32);
        let auth = store
            .reserve(registry.consume_catalog(&bearer, "project", &id).unwrap())
            .unwrap();
        let proof = fixture_mock_completion(
            &id,
            auth.attempt().review_digest(),
            RelayAttemptOperation::Catalog,
        );
        let other = private_temp();
        assert!(
            RelayAttemptJournal::new(other.path())
                .finish_mock(auth, &proof)
                .is_err()
        );
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
        assert!(
            store
                .list()
                .unwrap()
                .iter()
                .all(|r| r.state() == RelayAttemptState::Uncertain)
        );
        let id = "5".repeat(32);
        let auth = store
            .reserve(registry.consume_catalog(&bearer, "project", &id).unwrap())
            .unwrap();
        let proof = fixture_mock_completion(
            &id,
            auth.attempt().review_digest(),
            RelayAttemptOperation::Catalog,
        );
        // Losing the lock after reservation must not create a new lock or
        // rewrite the uncertainty row even with exact mock evidence.
        let before = fs::read(dir.path().join(FILE_NAME)).unwrap();
        fs::remove_file(dir.path().join(LOCK)).unwrap();
        assert!(store.finish_mock(auth, &proof).is_err());
        assert!(!dir.path().join(LOCK).exists());
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), before);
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
        assert_eq!(
            store.summary().unwrap().uncertain_count(),
            MAX_RELAY_ATTEMPTS
        );
        assert_eq!(store.summary().unwrap().remaining_capacity(), 0);
        assert_eq!(original, fs::read(&path).unwrap());
        let other = private_temp();
        for name in [KEY, FILE_NAME, LOCK] {
            fs::copy(dir.path().join(name), other.path().join(name)).unwrap();
        }
        assert!(RelayAttemptJournal::new(other.path()).list().is_err());
        assert!(RelayAttemptJournal::new(other.path()).summary().is_err());
        let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
        value["attempts"][0]["binding"]["review_digest"] = "b".repeat(64).into();
        let tampered = serde_json::to_vec(&value).unwrap();
        fs::write(&path, &tampered).unwrap();
        assert!(store.list().is_err());
        assert!(store.summary().is_err());
        assert!(store.reserve_binding(binding(1000)).is_err());
        assert_eq!(fs::read(&path).unwrap(), tampered);
        fs::write(&path, &original).unwrap();
        let key = fs::read(dir.path().join(KEY)).unwrap();
        fs::remove_file(dir.path().join(KEY)).unwrap();
        assert!(store.list().is_err());
        assert!(store.summary().is_err());
        assert!(store.reserve_binding(binding(1000)).is_err());
        assert!(!dir.path().join(KEY).exists());
        fs::copy(other.path().join(KEY), dir.path().join(KEY)).unwrap();
        assert_eq!(fs::read(dir.path().join(KEY)).unwrap(), key);
        fs::remove_file(dir.path().join(LOCK)).unwrap();
        assert!(store.list().is_err());
        assert!(store.summary().is_err());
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
        assert!(store.summary().is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.path().join(KEY), [0u8; 32]).unwrap();
        assert!(store.list().is_err());
        assert!(!dir.path().join(LOCK).exists());
    }
}

#[cfg(all(test, unix))]
mod provider_tests {
    use super::*;
    use crate::relay_session::{RelayBearer, RelaySessionRegistry};
    use std::time::Duration;
    fn private_temp() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }
    fn grant(id: &str) -> ConsumedRelayGrant {
        let registry = RelaySessionRegistry::new().unwrap();
        grant_from(&registry, id).0
    }
    fn grant_from(registry: &RelaySessionRegistry, id: &str) -> (ConsumedRelayGrant, RelayBearer) {
        let bearer = registry
            .issue(
                "private-project-label",
                RelayScope::TextApproval,
                Duration::from_secs(60),
            )
            .unwrap();
        let digest = "a".repeat(64);
        registry
            .approve_text(&bearer, "private-project-label", id, &digest)
            .unwrap();
        let grant = registry
            .consume_text(&bearer, "private-project-label", id, &digest)
            .unwrap();
        (grant, bearer)
    }
    fn fresh_deadline() -> std::time::Instant {
        std::time::Instant::now() + Duration::from_secs(60)
    }
    fn authorized(prompt: &str) -> AuthorizedOpenAiText {
        use crate::provider_openai_host::{OpenAiHostCredential, OpenAiTextReview};
        let review = OpenAiTextReview::prepare("fixture-model", prompt, 32).unwrap();
        let digest = review.digest().to_owned();
        review
            .confirm(
                &digest,
                OpenAiHostCredential::new("fixture-only-not-real-key".into()).unwrap(),
            )
            .unwrap()
    }
    #[test]
    fn fixed_adapter_fixture_seals_only_exact_consumed_invocation() {
        let registry = RelaySessionRegistry::new().unwrap();
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        for (i, status, state) in [
            (
                1,
                OpenAiTextStatus::Completed,
                RelayAttemptState::ProviderObservedCompleted,
            ),
            (
                2,
                OpenAiTextStatus::Incomplete,
                RelayAttemptState::ProviderObservedIncomplete,
            ),
            (
                3,
                OpenAiTextStatus::Rejected,
                RelayAttemptState::ProviderObservedRejected,
            ),
            (
                4,
                OpenAiTextStatus::Unknown,
                RelayAttemptState::ProviderUncertain,
            ),
        ] {
            let id = format!("{i:032x}");
            let grant_auth = authorized("private synthetic prompt");
            let digest = grant_auth.review_digest().to_owned();
            let auth = journal
                .reserve_provider(grant_from(&registry, &id).0, &digest)
                .unwrap();
            let result = journal
                .execute_provider_fixture(auth, grant_auth, status, fresh_deadline(), &registry)
                .unwrap();
            assert_eq!(result.state(), state);
            assert_eq!(result.attempt().state(), state);
            assert!(
                RelayAttemptJournal::new(dir.path())
                    .reserve_provider(grant(&id), &digest)
                    .is_err()
            );
        }
        let counts = RelayAttemptJournal::new(dir.path()).summary().unwrap();
        assert_eq!(counts.provider_observed_count(), 3);
        assert_eq!(counts.provider_uncertain_count(), 1);
        let stored = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        for forbidden in [
            "fixture-model",
            "private synthetic prompt",
            "synthetic private response",
            "fixture-only-not-real-key",
            "usage",
            "private-project-label",
        ] {
            assert!(!stored.contains(forbidden));
        }
    }
    #[test]
    fn wrong_review_root_and_pre_dispatch_tampering_never_invoke_adapter() {
        let registry = RelaySessionRegistry::new().unwrap();
        let dir = private_temp();
        let other = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let digest = authorized("exact fixture").review_digest().to_owned();
        let a = journal
            .reserve_provider(grant_from(&registry, &"1".repeat(32)).0, &digest)
            .unwrap();
        assert!(
            journal
                .execute_provider_with(
                    a,
                    authorized("changed fixture"),
                    fresh_deadline(),
                    &registry,
                    |_| panic!("wrong digest dispatched")
                )
                .is_err()
        );
        let b = journal
            .reserve_provider(grant_from(&registry, &"2".repeat(32)).0, &digest)
            .unwrap();
        assert!(
            RelayAttemptJournal::new(other.path())
                .execute_provider_with(
                    b,
                    authorized("exact fixture"),
                    fresh_deadline(),
                    &registry,
                    |_| panic!("wrong root dispatched")
                )
                .is_err()
        );
        assert_eq!(journal.summary().unwrap().provider_uncertain_count(), 2);
        let c = journal
            .reserve_provider(grant_from(&registry, &"3".repeat(32)).0, &digest)
            .unwrap();
        fs::write(dir.path().join(FILE_NAME), b"tampered").unwrap();
        assert!(
            journal
                .execute_provider_with(
                    c,
                    authorized("exact fixture"),
                    fresh_deadline(),
                    &registry,
                    |_| panic!("corrupt journal dispatched")
                )
                .is_err()
        );
        assert!(journal.summary().is_err());
    }
    #[test]
    fn expired_retained_deadline_after_journal_gate_never_dispatches() {
        let registry = RelaySessionRegistry::new().unwrap();
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let g = authorized("exact fixture");
        let digest = g.review_digest().to_owned();
        let id = "1".repeat(32);
        let a = journal
            .reserve_provider(grant_from(&registry, &id).0, &digest)
            .unwrap();
        assert!(
            journal
                .execute_provider_with(a, g, std::time::Instant::now(), &registry, |_| panic!(
                    "expired grant dispatched"
                ))
                .is_err()
        );
        assert_eq!(journal.summary().unwrap().provider_uncertain_count(), 1);
        assert!(journal.reserve_provider(grant(&id), &digest).is_err());
    }

    #[test]
    fn corruption_during_dispatch_refuses_observation_and_replay() {
        let registry = RelaySessionRegistry::new().unwrap();
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let id = "1".repeat(32);
        let g = authorized("exact fixture");
        let digest = g.review_digest().to_owned();
        let a = journal
            .reserve_provider(grant_from(&registry, &id).0, &digest)
            .unwrap();
        let mut calls = 0;
        let result = journal.execute_provider_with(a, g, fresh_deadline(), &registry, |g| {
            calls += 1;
            let outcome = crate::provider_openai_host::execute_openai_text_fixture(
                g,
                OpenAiTextStatus::Completed,
            );
            fs::write(dir.path().join(FILE_NAME), b"corrupt during dispatch").unwrap();
            outcome
        });
        assert_eq!(calls, 1);
        assert!(result.is_err());
        assert!(
            RelayAttemptJournal::new(dir.path())
                .reserve_provider(grant(&id), &digest)
                .is_err()
        );
        assert!(journal.summary().is_err());
    }
    #[test]
    fn interrupted_after_adapter_return_never_reconstructs_dispatch_authority() {
        let registry = RelaySessionRegistry::new().unwrap();
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let id = "1".repeat(32);
        let g = authorized("exact fixture");
        let digest = g.review_digest().to_owned();
        let a = journal
            .reserve_provider(grant_from(&registry, &id).0, &digest)
            .unwrap();
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = journal.execute_provider_with(a, g, fresh_deadline(), &registry, |g| {
                let result = crate::provider_openai_host::execute_openai_text_fixture(
                    g,
                    OpenAiTextStatus::Completed,
                )
                .unwrap();
                assert_eq!(result.status(), OpenAiTextStatus::Completed);
                panic!("synthetic interruption before durable finalize");
            });
        }));
        assert!(interrupted.is_err());
        let reopened = RelayAttemptJournal::new(dir.path());
        assert_eq!(reopened.summary().unwrap().provider_uncertain_count(), 1);
        assert_eq!(reopened.summary().unwrap().provider_observed_count(), 0);
        assert!(reopened.reserve_provider(grant(&id), &digest).is_err());
    }

    #[test]
    fn concurrent_distinct_adapter_outcomes_are_root_bound_and_not_lost() {
        let registry = RelaySessionRegistry::new().unwrap();
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let digest = authorized("same fixture").review_digest().to_owned();
        std::thread::scope(|scope| {
            let jobs = (1..=8)
                .map(|i| {
                    let auth = journal
                        .reserve_provider(grant_from(&registry, &format!("{i:032x}")).0, &digest)
                        .unwrap();
                    let journal = &journal;
                    let registry = &registry;
                    scope.spawn(move || {
                        journal
                            .execute_provider_fixture(
                                auth,
                                authorized("same fixture"),
                                OpenAiTextStatus::Completed,
                                fresh_deadline(),
                                registry,
                            )
                            .unwrap()
                            .state()
                    })
                })
                .collect::<Vec<_>>();
            assert!(
                jobs.into_iter()
                    .all(|job| job.join().unwrap() == RelayAttemptState::ProviderObservedCompleted)
            );
        });
        let counts = RelayAttemptJournal::new(dir.path()).summary().unwrap();
        assert_eq!(counts.provider_observed_count(), 8);
        assert_eq!(counts.total_count(), 8);
    }
    #[test]
    fn revoked_or_foreign_registry_after_reservation_never_invokes_adapter() {
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let foreign = RelaySessionRegistry::new().unwrap();
        let digest = authorized("exact fixture").review_digest().to_owned();
        let id1 = "1".repeat(32);
        let id2 = "2".repeat(32);
        let (g, bearer) = grant_from(&registry, &id1);
        let a = journal.reserve_provider(g, &digest).unwrap();
        registry.revoke(&bearer).unwrap();
        assert!(
            journal
                .execute_provider_with(
                    a,
                    authorized("exact fixture"),
                    fresh_deadline(),
                    &registry,
                    |_| panic!("revoked grant dispatched")
                )
                .is_err()
        );
        let (g, _) = grant_from(&registry, &id2);
        let b = journal.reserve_provider(g, &digest).unwrap();
        // Foreign registry has its own consumed exact same request, scope and digest.
        let (_foreign_grant, _foreign_bearer) = grant_from(&foreign, &id2);
        assert!(
            journal
                .execute_provider_with(
                    b,
                    authorized("exact fixture"),
                    fresh_deadline(),
                    &foreign,
                    |_| panic!("foreign registry dispatched")
                )
                .is_err()
        );
        let summary = journal.summary().unwrap();
        assert_eq!(summary.provider_uncertain_count(), 2);
        assert_eq!(summary.provider_observed_count(), 0);
        assert!(journal.reserve_provider(grant(&id1), &digest).is_err());
        assert!(journal.reserve_provider(grant(&id2), &digest).is_err());
    }
    #[test]
    fn revocation_while_durable_gate_waits_never_invokes_adapter() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        };
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let id = "3".repeat(32);
        let g = authorized("exact fixture");
        let digest = g.review_digest().to_owned();
        let (session_grant, bearer) = grant_from(&registry, &id);
        let auth = journal.reserve_provider(session_grant, &digest).unwrap();
        let lock = open_existing(dir.path(), LOCK, true).unwrap().unwrap();
        FileExt::lock_exclusive(&lock).unwrap();
        let calls = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let (started, wait) = mpsc::channel();
            let (done, finished) = mpsc::channel();
            let journal = &journal;
            let registry = &registry;
            let calls = &calls;
            let job = scope.spawn(move || {
                started.send(()).unwrap();
                let result =
                    journal.execute_provider_with(auth, g, fresh_deadline(), registry, |g| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        crate::provider_openai_host::execute_openai_text_fixture(
                            g,
                            OpenAiTextStatus::Completed,
                        )
                    });
                done.send(result.is_err()).unwrap();
            });
            wait.recv().unwrap();
            let blocked = finished.recv_timeout(Duration::from_millis(50)).is_err();
            let revoked = registry.revoke(&bearer).is_ok();
            drop(lock);
            let result = finished.recv_timeout(Duration::from_secs(5));
            job.join().unwrap();
            assert!(blocked && revoked && result == Ok(true));
        });
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let summary = RelayAttemptJournal::new(dir.path()).summary().unwrap();
        assert_eq!(summary.provider_uncertain_count(), 1);
        assert_eq!(summary.provider_observed_count(), 0);
        assert!(journal.reserve_provider(grant(&id), &digest).is_err());
    }

    #[test]
    fn provider_observation_disk_schema_is_metadata_only_and_bearer_free() {
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let id = "4".repeat(32);
        let g = authorized("private schema fixture");
        let digest = g.review_digest().to_owned();
        let (session_grant, bearer) = grant_from(&registry, &id);
        let auth = journal.reserve_provider(session_grant, &digest).unwrap();
        let observed = journal
            .execute_provider_fixture(
                auth,
                g,
                OpenAiTextStatus::Completed,
                fresh_deadline(),
                &registry,
            )
            .unwrap();
        assert_eq!(
            observed.state(),
            RelayAttemptState::ProviderObservedCompleted
        );
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!bearer.contains_presented_value(&text));
        for forbidden in [
            id.as_str(),
            digest.as_str(),
            &"a".repeat(64),
            "private schema fixture",
            "fixture-model",
            "fixture-only-not-real-key",
            "synthetic private response",
            "private-project-label",
        ] {
            assert!(!text.contains(forbidden));
        }
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let keys = |value: &serde_json::Value| {
            value
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
        };
        let exact = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(keys(&json), exact(&["version", "attempts", "mac"]));
        let row = &json["attempts"][0];
        assert_eq!(keys(row), exact(&["sequence", "binding", "state"]));
        let binding = &row["binding"];
        assert_eq!(
            keys(binding),
            exact(&["request_id", "review_digest", "operation"])
        );
        assert!(hex(binding["request_id"].as_str().unwrap(), 32));
        assert!(hex(binding["review_digest"].as_str().unwrap(), 64));
        assert_eq!(binding["operation"], "provider_text");
        assert_eq!(row["state"], "provider_observed_completed");
    }

    #[test]
    fn provider_crash_restart_cross_mode_replay_and_private_binding() {
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let id = "1".repeat(32);
        let digest = "b".repeat(64);
        let auth = journal.reserve_provider(grant(&id), &digest).unwrap();
        journal.check_reserved(&auth).unwrap();
        assert_eq!(auth.attempt().state(), RelayAttemptState::ProviderUncertain);
        let stored = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(
            !stored.contains(&id)
                && !stored.contains(&digest)
                && !stored.contains(&"a".repeat(64))
                && !stored.contains("private-project-label")
        );
        drop(auth);
        let reopened = RelayAttemptJournal::new(dir.path());
        assert_eq!(reopened.summary().unwrap().provider_uncertain_count(), 1);
        assert_eq!(reopened.summary().unwrap().total_count(), 1);
        assert!(reopened.reserve_provider(grant(&id), &digest).is_err());
        assert!(reopened.reserve(grant(&id)).is_err());
        let id2 = "2".repeat(32);
        drop(reopened.reserve(grant(&id2)).unwrap());
        assert!(reopened.reserve_provider(grant(&id2), &digest).is_err());
    }
    #[test]
    fn provider_fixture_terminal_proof_is_exact_and_metadata_only() {
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let digest = "b".repeat(64);
        for (number, status, state) in [
            (
                1,
                OpenAiTextStatus::Completed,
                RelayAttemptState::ProviderObservedCompleted,
            ),
            (
                2,
                OpenAiTextStatus::Incomplete,
                RelayAttemptState::ProviderObservedIncomplete,
            ),
            (
                3,
                OpenAiTextStatus::Rejected,
                RelayAttemptState::ProviderObservedRejected,
            ),
        ] {
            let id = format!("{number:032x}");
            let auth = journal.reserve_provider(grant(&id), &digest).unwrap();
            let proof = ProviderVerifiedOutcome::fixture(&auth, status);
            let result = journal.finish_provider(auth, proof).unwrap();
            assert_eq!(result.state(), state);
            assert!(journal.reserve_provider(grant(&id), &digest).is_err());
        }
        let summary = RelayAttemptJournal::new(dir.path()).summary().unwrap();
        assert_eq!(summary.provider_observed_count(), 3);
        assert_eq!(summary.mock_completed_count(), 0);
        let stored = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(
            !stored.contains("usage") && !stored.contains("model") && !stored.contains("prompt")
        );
    }
    #[test]
    fn keyed_provider_binding_detects_wrong_review_and_rejects_mock_proof() {
        use crate::relay_mock_backend::fixture_mock_completion;
        let dir = private_temp();
        let other = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let other_journal = RelayAttemptJournal::new(other.path());
        let id = "1".repeat(32);
        let digest = "b".repeat(64);
        let mut a = journal.reserve_provider(grant(&id), &digest).unwrap();
        let b = other_journal.reserve_provider(grant(&id), &digest).unwrap();
        assert_ne!(a.attempt().request_id(), b.attempt().request_id());
        assert_ne!(a.attempt().review_digest(), b.attempt().review_digest());
        a.provider_digest = Some("c".repeat(64));
        assert!(journal.check_reserved(&a).is_err());
        a.provider_digest = Some(digest.clone());
        journal.check_reserved(&a).unwrap();
        let cross = ProviderVerifiedOutcome::fixture(&b, OpenAiTextStatus::Completed);
        assert!(journal.finish_provider(a, cross).is_err());
        let mock = fixture_mock_completion(
            b.attempt().request_id(),
            b.attempt().review_digest(),
            RelayAttemptOperation::ProviderText,
        );
        assert!(other_journal.finish_mock(b, &mock).is_err());
        assert_eq!(journal.summary().unwrap().provider_uncertain_count(), 1);
        assert_eq!(
            other_journal.summary().unwrap().provider_uncertain_count(),
            1
        );
    }
    #[test]
    fn invalid_provider_scope_and_malformed_digest_do_not_initialize() {
        let dir = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let registry = RelaySessionRegistry::new().unwrap();
        let bearer = registry
            .issue(
                "private-project-label",
                RelayScope::CatalogRead,
                Duration::from_secs(60),
            )
            .unwrap();
        let catalog = registry
            .consume_catalog(&bearer, "private-project-label", &"1".repeat(32))
            .unwrap();
        assert!(journal.reserve_provider(catalog, &"b".repeat(64)).is_err());
        assert!(
            journal
                .reserve_provider(grant(&"2".repeat(32)), "not-a-digest")
                .is_err()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn provider_unknown_wrong_root_wrong_attempt_and_corruption_never_complete() {
        let dir = private_temp();
        let other = private_temp();
        let journal = RelayAttemptJournal::new(dir.path());
        let digest = "b".repeat(64);
        let id1 = "1".repeat(32);
        let id2 = "2".repeat(32);
        let a = journal.reserve_provider(grant(&id1), &digest).unwrap();
        let b = journal.reserve_provider(grant(&id2), &digest).unwrap();
        let proof = ProviderVerifiedOutcome::fixture(&a, OpenAiTextStatus::Completed);
        assert!(journal.finish_provider(b, proof).is_err());
        let proof = ProviderVerifiedOutcome::fixture(&a, OpenAiTextStatus::Completed);
        assert!(
            RelayAttemptJournal::new(other.path())
                .finish_provider(a, proof)
                .is_err()
        );
        let c = journal
            .reserve_provider(grant(&"3".repeat(32)), &digest)
            .unwrap();
        let unknown = ProviderVerifiedOutcome::fixture(&c, OpenAiTextStatus::Unknown);
        assert!(journal.finish_provider(c, unknown).is_err());
        assert_eq!(journal.summary().unwrap().provider_uncertain_count(), 3);
        let d = journal
            .reserve_provider(grant(&"4".repeat(32)), &digest)
            .unwrap();
        let proof = ProviderVerifiedOutcome::fixture(&d, OpenAiTextStatus::Completed);
        fs::write(dir.path().join(FILE_NAME), b"corrupt").unwrap();
        assert!(journal.finish_provider(d, proof).is_err());
        assert!(journal.list().is_err());
    }
}
