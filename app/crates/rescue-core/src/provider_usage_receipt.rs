//! Explicit, local-only historical metadata from a sealed host text result.
//! No automatic recording, inference, retry, account/agent association,
//! provider usage estimate or connection authority. A repeated review digest
//! may represent separate actual executions; consuming each outcome prevents
//! recording the same in-memory observation twice. Missing usage is not zero.
//! The trusted private root and private MAC key do not protect against a
//! hostile same-UID process that controls both files or rolls them back.
//! Review digests remain sensitive private metadata (not authentication).
use crate::{
    RescueError, Result, open_regular,
    provider_openai_host::{OpenAiTextOutcome, OpenAiTextStatus},
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
pub const MAX_PROVIDER_USAGE_RECEIPTS: usize = 128;
const LOCK: &str = ".provider-usage.lock";
const KEY: &str = ".provider-usage-key";
const FILE_NAME: &str = ".provider-usage.json";
const MAX_FILE: usize = 128 * 1024;
fn invalid() -> RescueError {
    RescueError::Invalid("invalid private provider usage receipt")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportedTextStatus {
    Completed,
    Incomplete,
    Rejected,
    Unknown,
}
impl From<OpenAiTextStatus> for ReportedTextStatus {
    fn from(status: OpenAiTextStatus) -> Self {
        match status {
            OpenAiTextStatus::Completed => Self::Completed,
            OpenAiTextStatus::Incomplete => Self::Incomplete,
            OpenAiTextStatus::Rejected => Self::Rejected,
            OpenAiTextStatus::Unknown => Self::Unknown,
        }
    }
}
/// Provider-reported token counters, not pricing, quota or locally estimated
/// consumption. Available only as part of an exact historical receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageCounters {
    input: u64,
    output: u64,
    total: u64,
}
impl UsageCounters {
    fn new_checked(input: u64, output: u64, total: u64) -> Result<Self> {
        if input.checked_add(output) != Some(total) {
            return Err(invalid());
        }
        Ok(Self {
            input,
            output,
            total,
        })
    }
    pub fn input_tokens(&self) -> u64 {
        self.input
    }
    pub fn output_tokens(&self) -> u64 {
        self.output
    }
    pub fn total_tokens(&self) -> u64 {
        self.total
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderUsageReceipt {
    data: ReceiptData,
}
impl std::fmt::Debug for ProviderUsageReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderUsageReceipt")
            .field("sequence", &self.sequence())
            .field("status", &self.status())
            .field("usage", &self.usage())
            .finish_non_exhaustive()
    }
}
impl ProviderUsageReceipt {
    pub fn sequence(&self) -> u64 {
        self.data.sequence
    }
    pub fn review_digest(&self) -> &str {
        &self.data.review_digest
    }
    pub fn status(&self) -> ReportedTextStatus {
        self.data.status
    }
    pub fn usage(&self) -> Option<UsageCounters> {
        self.data
            .usage
            .as_ref()
            .and_then(|u| UsageCounters::new_checked(u.input, u.output, u.total).ok())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUsage {
    input: u64,
    output: u64,
    total: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptData {
    sequence: u64,
    review_digest: String,
    status: ReportedTextStatus,
    usage: Option<RawUsage>,
}
impl ReceiptData {
    fn validate(&self) -> Result<()> {
        if self.sequence == 0
            || self.review_digest.len() != 64
            || !self
                .review_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid());
        }
        if let Some(u) = &self.usage {
            UsageCounters::new_checked(u.input, u.output, u.total)?;
            if matches!(
                self.status,
                ReportedTextStatus::Rejected | ReportedTextStatus::Unknown
            ) {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    receipts: Vec<ReceiptData>,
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
    fn mac(&self, key: &[u8; 32], receipts: &[ReceiptData]) -> Result<String> {
        let mut h = blake3::Hasher::new_keyed(key);
        h.update(b"agent-rescue/provider-host-text-receipts/v1\0");
        let path = self.path.as_os_str().as_encoded_bytes();
        h.update(&(path.len() as u64).to_le_bytes());
        h.update(path);
        h.update(&self.dev.to_le_bytes());
        h.update(&self.ino.to_le_bytes());
        h.update(&serde_json::to_vec(receipts)?);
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
fn load(identity: &RootIdentity) -> Result<(Option<[u8; 32]>, Vec<ReceiptData>)> {
    match (
        read(&identity.path, KEY, 32)?,
        read(&identity.path, FILE_NAME, MAX_FILE)?,
    ) {
        (None, None) => Ok((None, vec![])),
        (Some(key), Some(bytes)) => {
            let key: [u8; 32] = key.try_into().map_err(|_| invalid())?;
            let e: Envelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if e.version != 1
                || e.receipts.is_empty()
                || e.receipts.len() > MAX_PROVIDER_USAGE_RECEIPTS
                || e.mac != identity.mac(&key, &e.receipts)?
            {
                return Err(invalid());
            }
            for (i, r) in e.receipts.iter().enumerate() {
                r.validate()?;
                if r.sequence != i as u64 + 1 {
                    return Err(invalid());
                }
            }
            Ok((Some(key), e.receipts))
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
/// Explicit host-local metadata storage. No receipt or key created when
/// listing. Requires an existing trusted private Unix directory; unsupported
/// platforms fail closed rather than silently weakening root identity.
pub struct ProviderUsageReceiptStore {
    root: PathBuf,
}
/// Advisory capacity/integrity preflight bound to one exact existing private
/// root. It reserves no slot, grants no network authority and cannot ensure
/// future save success. Consuming it rechecks the root and current store.
pub struct ProviderUsageRecordPermit {
    root: PathBuf,
    identity: RootIdentity,
}
impl ProviderUsageRecordPermit {
    pub fn record(self, outcome: OpenAiTextOutcome) -> Result<ProviderUsageReceipt> {
        ProviderUsageReceiptStore::new(self.root).append(outcome_data(outcome), self.identity)
    }
}
fn outcome_data(outcome: OpenAiTextOutcome) -> ReceiptData {
    ReceiptData {
        sequence: 1,
        review_digest: outcome.review_digest().to_owned(),
        status: outcome.status().into(),
        usage: outcome.usage().map(|u| RawUsage {
            input: u.input_tokens(),
            output: u.output_tokens(),
            total: u.total_tokens(),
        }),
    }
}
impl ProviderUsageReceiptStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    pub fn list(&self) -> Result<Vec<ProviderUsageReceipt>> {
        let identity = RootIdentity::capture(&self.root)?;
        self.read_records(&identity)
    }
    fn read_records(&self, identity: &RootIdentity) -> Result<Vec<ProviderUsageReceipt>> {
        let Some(lock) = lock(&identity.path, false)? else {
            if RootIdentity::capture(&self.root)? != *identity {
                return Err(invalid());
            }
            return Ok(vec![]);
        };
        let (_, records) = load(identity)?;
        check_lock(&identity.path, &lock)?;
        if RootIdentity::capture(&self.root)? != *identity {
            return Err(invalid());
        }
        Ok(records
            .into_iter()
            .map(|data| ProviderUsageReceipt { data })
            .collect())
    }
    /// Read-only root/cap/integrity check for a requested receipt before a
    /// potentially paid dispatch. No parent, key, lock or file is created.
    /// This does not authorize dispatch or guarantee capacity at record time.
    pub fn preflight_record(&self) -> Result<ProviderUsageRecordPermit> {
        let identity = RootIdentity::capture(&self.root)?;
        if self.read_records(&identity)?.len() >= MAX_PROVIDER_USAGE_RECEIPTS {
            return Err(invalid());
        }
        Ok(ProviderUsageRecordPermit {
            root: self.root.clone(),
            identity,
        })
    }
    /// Explicitly consume one sealed provider response. The caller can
    /// inspect inert output before this call, but no output is retained.
    /// A cap or save failure does not imply permission to repeat the request.
    pub fn record(&self, outcome: OpenAiTextOutcome) -> Result<ProviderUsageReceipt> {
        let identity = RootIdentity::capture(&self.root)?;
        self.append(outcome_data(outcome), identity)
    }
    fn append(
        &self,
        mut data: ReceiptData,
        identity: RootIdentity,
    ) -> Result<ProviderUsageReceipt> {
        data.validate()?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        let lock = lock(&identity.path, true)?.ok_or_else(invalid)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        let (key, mut receipts) = load(&identity)?;
        if receipts.len() >= MAX_PROVIDER_USAGE_RECEIPTS {
            return Err(invalid());
        }
        data.sequence = receipts.len() as u64 + 1;
        receipts.push(data.clone());
        let key = match key {
            Some(k) => k,
            None => new_key(&identity.path)?,
        };
        let envelope = Envelope {
            version: 1,
            mac: identity.mac(&key, &receipts)?,
            receipts,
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
        Ok(ProviderUsageReceipt { data })
    }
}
#[cfg(all(test, unix))]
fn private_test_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn no_history_does_not_initialize_storage() {
        let root = private_test_dir();
        let store = ProviderUsageReceiptStore::new(root.path());
        assert!(store.list().unwrap().is_empty());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
    #[test]
    fn reported_usage_does_not_infer_or_overflow() {
        assert!(UsageCounters::new_checked(u64::MAX, 1, 0).is_err());
        assert!(UsageCounters::new_checked(2, 3, 6).is_err());
        assert_eq!(
            UsageCounters::new_checked(2, 3, 5).unwrap().total_tokens(),
            5
        );
    }
}

#[cfg(all(test, unix))]
mod durable_tests {
    use super::*;
    use crate::provider_openai_host::fixture_text_outcome;
    #[test]
    fn preflight_never_initializes_and_permit_cannot_follow_root_replacement() {
        use std::os::unix::fs::PermissionsExt;
        let outer = tempfile::tempdir().unwrap();
        let path = outer.path().join("receipts");
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let store = ProviderUsageReceiptStore::new(&path);
        let permit = store.preflight_record().unwrap();
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        fs::rename(&path, outer.path().join("old")).unwrap();
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            permit
                .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
                .is_err()
        );
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        assert_eq!(fs::read_dir(outer.path().join("old")).unwrap().count(), 0);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(store.preflight_record().is_err());
    }
    #[test]
    fn independently_consumed_same_digest_gets_separate_historical_receipts() {
        let root = private_test_dir();
        let store = ProviderUsageReceiptStore::new(root.path());
        let first = fixture_text_outcome(OpenAiTextStatus::Completed, true);
        let digest = first.review_digest().to_owned();
        let text = first.text().unwrap().to_owned();
        let r = store.preflight_record().unwrap().record(first).unwrap();
        assert_eq!(r.sequence(), 1);
        assert_eq!(r.review_digest(), digest);
        assert_eq!(r.status(), ReportedTextStatus::Completed);
        assert_eq!(r.usage().unwrap().total_tokens(), 15);
        assert_eq!(r.usage().unwrap().input_tokens(), 12);
        assert_eq!(r.usage().unwrap().output_tokens(), 3);
        let second = fixture_text_outcome(OpenAiTextStatus::Completed, true);
        assert_eq!(second.review_digest(), digest);
        assert_eq!(store.record(second).unwrap().sequence(), 2);
        let unknown = store
            .record(fixture_text_outcome(OpenAiTextStatus::Unknown, false))
            .unwrap();
        assert_eq!(unknown.status(), ReportedTextStatus::Unknown);
        assert_eq!(unknown.usage(), None);
        let incomplete = store
            .record(fixture_text_outcome(OpenAiTextStatus::Incomplete, false))
            .unwrap();
        assert_eq!(incomplete.status(), ReportedTextStatus::Incomplete);
        assert_eq!(incomplete.usage(), None);
        let records = ProviderUsageReceiptStore::new(root.path()).list().unwrap();
        assert_eq!(records.len(), 4);
        assert_eq!(records[0], r);
        let stored = fs::read_to_string(root.path().join(FILE_NAME)).unwrap();
        assert!(!stored.contains(&text));
        let schema: serde_json::Value = serde_json::from_str(&stored).unwrap();
        for row in schema["receipts"].as_array().unwrap() {
            assert_eq!(row.as_object().unwrap().len(), 4);
            assert!(
                row.get("model").is_none()
                    && row.get("input").is_none()
                    && row.get("output").is_none()
            );
        }
    }

    #[test]
    fn bound_and_tamper_never_overwrite_or_evict_old_metadata() {
        let root = private_test_dir();
        let store = ProviderUsageReceiptStore::new(root.path());
        let permit = store.preflight_record().unwrap();
        for _ in 0..MAX_PROVIDER_USAGE_RECEIPTS {
            store
                .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
                .unwrap();
        }
        let path = root.path().join(FILE_NAME);
        let original = fs::read(&path).unwrap();
        assert!(store.preflight_record().is_err());
        assert!(
            permit
                .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
                .is_err()
        );
        assert!(
            store
                .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        let mut data: serde_json::Value = serde_json::from_slice(&original).unwrap();
        data["receipts"][0]["usage"]["total"] = 16.into();
        let tampered = serde_json::to_vec(&data).unwrap();
        fs::write(&path, &tampered).unwrap();
        assert!(store.list().is_err());
        assert!(store.preflight_record().is_err());
        assert!(
            store
                .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), tampered);
        fs::write(&path, &original).unwrap();
        fs::remove_file(root.path().join(KEY)).unwrap();
        assert!(store.list().is_err());
        assert!(
            store
                .record(fixture_text_outcome(OpenAiTextStatus::Unknown, false))
                .is_err()
        );
        assert!(!root.path().join(KEY).exists());
    }

    #[test]
    fn concurrent_consumption_sequence_and_copied_metadata_root_bound() {
        let root = private_test_dir();
        let store = ProviderUsageReceiptStore::new(root.path());
        let mut seq = std::thread::scope(|s| {
            let jobs = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        store
                            .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
                            .unwrap()
                            .sequence()
                    })
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        seq.sort_unstable();
        assert_eq!(seq, (1..=8).collect::<Vec<_>>());
        let other = private_test_dir();
        for f in [KEY, FILE_NAME, LOCK] {
            fs::copy(root.path().join(f), other.path().join(f)).unwrap();
        }
        assert!(ProviderUsageReceiptStore::new(other.path()).list().is_err());
    }
}
