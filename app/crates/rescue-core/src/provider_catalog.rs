//! Descriptive provider profiles in trusted app-private local storage.
//! Profiles are never connections, agents, credentials, endpoints, models,
//! usage evidence or authority to contact a provider. No automatic fallback.
//! Checksums detect accidental corruption, not a malicious same-UID actor
//! who can rewrite both data and checksum or roll back the whole store.
use crate::{RescueError, Result, open_regular};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const MAX_PROVIDER_PROFILES: usize = 32;
pub const MAX_PROVIDER_LABEL_BYTES: usize = 64;
const MAX_FILE: usize = 32 * 1024;
const FILE_NAME: &str = ".provider-profiles.json";
const LOCK: &str = ".provider-profiles.lock";
fn invalid() -> RescueError {
    RescueError::Invalid("invalid provider profile metadata")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[serde(rename = "openai")]
    OpenAi,
    Anthropic,
    Gemini,
    #[serde(rename = "openrouter")]
    OpenRouter,
    Local,
    Custom,
}
pub const SUPPORTED_PROVIDERS: [ProviderKind; 6] = [
    ProviderKind::OpenAi,
    ProviderKind::Anthropic,
    ProviderKind::Gemini,
    ProviderKind::OpenRouter,
    ProviderKind::Local,
    ProviderKind::Custom,
];
impl ProviderKind {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Local => "Local",
            Self::Custom => "Custom",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderProfileStatus {
    Disconnected,
}

/// Local profile metadata. The disconnected state is a fixed property of
/// this foundation, not an observation of any actual provider account.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderProfile {
    data: ProfileData,
}
impl std::fmt::Debug for ProviderProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderProfile")
            .field("provider", &self.provider())
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}
impl ProviderProfile {
    pub fn id(&self) -> &str {
        &self.data.id
    }
    pub fn provider(&self) -> ProviderKind {
        self.data.provider
    }
    pub fn label(&self) -> &str {
        &self.data.label
    }
    pub fn status(&self) -> ProviderProfileStatus {
        ProviderProfileStatus::Disconnected
    }
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ProviderProfileSnapshot {
    revision: u64,
    profiles: Vec<ProviderProfile>,
}
impl ProviderProfileSnapshot {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn profiles(&self) -> &[ProviderProfile] {
        &self.profiles
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileData {
    id: String,
    provider: ProviderKind,
    label: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    revision: u64,
    profiles: Vec<ProfileData>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    registry: Registry,
    checksum: String,
}

// Preserve the original shape restriction while reading historical records.
fn legacy_credential_shaped(value: &str) -> bool {
    // This is a conservative input filter, NOT a secret detector. The user
    // must use non-secret descriptive labels; arbitrary secret strings cannot
    // reliably be recognized by syntax alone.
    let lower = value.to_ascii_lowercase();
    lower.split(' ').any(|word| {
        let prefixes = [
            "sk-",
            "sk_",
            "ghp_",
            "gho_",
            "github_pat_",
            "glpat-",
            "xoxb-",
            "xoxp-",
            "aiza",
            "eyj",
            "bearer",
            "api_key",
            "apikey",
            "token-",
            "secret-",
        ];
        prefixes.iter().any(|prefix| word.starts_with(prefix))
            || word.split(['-', '_']).any(|segment| segment.len() > 24)
    })
}
// Registration-only tightening; existing W1 records are not silently
// changed or erased. This is a shape filter, not a universal secret detector.
fn credential_shaped(value: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xapp-",
        "xoxa-",
        "xoxr-",
        "xoxs-",
        "aiza",
        "eyj",
        "bearer",
        "api_key",
        "apikey",
        "api key",
        "token_",
        "token-",
        "secret_",
        "secret-",
        "password_",
    ];
    let lower = value.to_ascii_lowercase();
    legacy_credential_shaped(value)
        || value.contains('@')
        || value.contains("://")
        || PREFIXES.iter().any(|prefix| {
            lower.match_indices(prefix).any(|(offset, _)| {
                offset == 0 || !lower.as_bytes()[offset - 1].is_ascii_alphanumeric()
            })
        })
        || value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|s| s.len() > 24)
}
fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 32
        || !id.as_bytes()[0].is_ascii_alphabetic()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || legacy_credential_shaped(id)
    {
        return Err(invalid());
    }
    Ok(())
}
fn validate_label(label: &str) -> Result<()> {
    if label.is_empty()
        || label.len() > MAX_PROVIDER_LABEL_BYTES
        || label.trim() != label
        || label.contains("  ")
        || !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'_'))
        || !label.bytes().any(|b| b.is_ascii_alphabetic())
        || legacy_credential_shaped(label)
    {
        return Err(invalid());
    }
    Ok(())
}
impl Registry {
    fn validate(&self) -> Result<()> {
        if self.profiles.len() > MAX_PROVIDER_PROFILES
            || (self.revision == 0 && !self.profiles.is_empty())
            || self
                .profiles
                .windows(2)
                .any(|pair| pair[0].id >= pair[1].id)
        {
            return Err(invalid());
        }
        for profile in &self.profiles {
            validate_id(&profile.id)?;
            validate_label(&profile.label)?;
        }
        Ok(())
    }
    fn checksum(&self) -> Result<String> {
        let mut hash = blake3::Hasher::new();
        hash.update(b"agent-rescue/provider-profile-metadata/v1\0");
        hash.update(&serde_json::to_vec(self)?);
        Ok(hash.finalize().to_hex().to_string())
    }
    fn into_snapshot(self) -> ProviderProfileSnapshot {
        ProviderProfileSnapshot {
            revision: self.revision,
            profiles: self
                .profiles
                .into_iter()
                .map(|data| ProviderProfile { data })
                .collect(),
        }
    }
}

// Same verified Android-only filesDir exception as checkout_private_root.
// The platform supplies a trusted app root; mode alone is not authority.
#[cfg(unix)]
fn root_permissions_ok(mode: u32, uid: u32, gid: u32, euid: u32, egid: u32, android: bool) -> bool {
    uid == euid
        && (mode & 0o022 == 0 || (android && mode & 0o7777 == 0o771 && uid == gid && gid == egid))
}
#[derive(PartialEq, Eq)]
struct RootIdentity {
    path: PathBuf,
    dev: u64,
    ino: u64,
}
impl RootIdentity {
    fn capture(path: &Path) -> Result<Self> {
        if path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(invalid());
        }
        let normalized: PathBuf = path.components().collect();
        let canonical = fs::canonicalize(&normalized)?;
        let meta = fs::symlink_metadata(&normalized)?;
        if !meta.is_dir() {
            return Err(invalid());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let resolved = fs::symlink_metadata(&canonical)?;
            if !root_permissions_ok(
                meta.mode(),
                meta.uid(),
                meta.gid(),
                unsafe { libc::geteuid() },
                unsafe { libc::getegid() },
                cfg!(target_os = "android"),
            ) || meta.dev() != resolved.dev()
                || meta.ino() != resolved.ino()
            {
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
            Ok(Self {
                path: canonical,
                dev: 0,
                ino: 0,
            })
        }
    }
}
fn private_file(file: &File) -> Result<()> {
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
fn existing_file(root: &Path, name: &str, writable: bool) -> Result<Option<File>> {
    match open_regular(
        OpenOptions::new().read(true).write(writable),
        &root.join(name),
    ) {
        Ok(f) => {
            private_file(&f)?;
            Ok(Some(f))
        }
        Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn state_exists(root: &Path) -> Result<bool> {
    match fs::symlink_metadata(root.join(FILE_NAME)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn check_lock(root: &Path, lock: &File) -> Result<()> {
    private_file(lock)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let held = lock.metadata()?;
        let live = fs::symlink_metadata(root.join(LOCK))?;
        if !live.is_file() || live.dev() != held.dev() || live.ino() != held.ino() {
            return Err(invalid());
        }
    }
    Ok(())
}
fn write_lock(root: &Path) -> Result<File> {
    let lock = match existing_file(root, LOCK, true)? {
        Some(lock) => lock,
        None => {
            if state_exists(root)? {
                existing_file(root, LOCK, true)?.ok_or_else(invalid)?
            } else {
                match open_regular(
                    OpenOptions::new().read(true).write(true).create_new(true),
                    &root.join(LOCK),
                ) {
                    Ok(lock) => lock,
                    Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        existing_file(root, LOCK, true)?.ok_or_else(invalid)?
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    };
    private_file(&lock)?;
    FileExt::lock_exclusive(&lock)?;
    check_lock(root, &lock)?;
    Ok(lock)
}
fn read_registry(root: &Path) -> Result<Registry> {
    let Some(file) = existing_file(root, FILE_NAME, false)? else {
        return Ok(Registry::default());
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE {
        return Err(invalid());
    }
    let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if envelope.version != 1
        || envelope.registry.revision == 0
        || envelope.checksum != envelope.registry.checksum()?
    {
        return Err(invalid());
    }
    envelope.registry.validate()?;
    Ok(envelope.registry)
}

/// Existing app-private directory only. Reading missing profiles never
/// initializes the directory, file or lock. Changes are explicit and revision
/// guarded. Metadata is not written to the original vault or provider.
pub struct ProviderProfileStore {
    root: PathBuf,
}
impl ProviderProfileStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    pub fn load(&self) -> Result<ProviderProfileSnapshot> {
        let identity = RootIdentity::capture(&self.root)?;
        let lock = match existing_file(&identity.path, LOCK, false)? {
            Some(lock) => lock,
            None => {
                let exists = state_exists(&identity.path)?;
                match existing_file(&identity.path, LOCK, false)? {
                    Some(lock) => lock,
                    None => {
                        if exists || RootIdentity::capture(&self.root)? != identity {
                            return Err(invalid());
                        }
                        return Ok(Registry::default().into_snapshot());
                    }
                }
            }
        };
        FileExt::lock_shared(&lock)?;
        check_lock(&identity.path, &lock)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        let registry = read_registry(&identity.path)?;
        check_lock(&identity.path, &lock)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        Ok(registry.into_snapshot())
    }
    pub fn register(
        &self,
        expected_revision: u64,
        id: &str,
        provider: ProviderKind,
        label: &str,
    ) -> Result<ProviderProfileSnapshot> {
        validate_id(id)?;
        validate_label(label)?;
        if credential_shaped(id) || credential_shaped(label) {
            return Err(invalid());
        }
        self.change(expected_revision, |r| {
            if r.profiles.len() >= MAX_PROVIDER_PROFILES {
                return Err(invalid());
            }
            let i = r
                .profiles
                .binary_search_by(|p| p.id.as_str().cmp(id))
                .err()
                .ok_or_else(invalid)?;
            r.profiles.insert(
                i,
                ProfileData {
                    id: id.to_owned(),
                    provider,
                    label: label.to_owned(),
                },
            );
            Ok(())
        })
    }
    pub fn remove(&self, expected_revision: u64, id: &str) -> Result<ProviderProfileSnapshot> {
        validate_id(id)?;
        self.change(expected_revision, |r| {
            let i = r
                .profiles
                .binary_search_by(|p| p.id.as_str().cmp(id))
                .map_err(|_| invalid())?;
            r.profiles.remove(i);
            Ok(())
        })
    }
    fn change(
        &self,
        expected: u64,
        modify: impl FnOnce(&mut Registry) -> Result<()>,
    ) -> Result<ProviderProfileSnapshot> {
        let identity = RootIdentity::capture(&self.root)?;
        let lock = write_lock(&identity.path)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        let mut registry = read_registry(&identity.path)?;
        if registry.revision != expected {
            return Err(RescueError::Conflict {
                expected: Some(expected),
                actual: Some(registry.revision),
            });
        }
        modify(&mut registry)?;
        registry.revision = registry.revision.checked_add(1).ok_or_else(invalid)?;
        registry.validate()?;
        let envelope = Envelope {
            version: 1,
            checksum: registry.checksum()?,
            registry,
        };
        let bytes = serde_json::to_vec(&envelope)?;
        if bytes.len() > MAX_FILE {
            return Err(invalid());
        }
        let mut temporary = tempfile::NamedTempFile::new_in(&identity.path)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        check_lock(&identity.path, &lock)?;
        if RootIdentity::capture(&self.root)? != identity {
            return Err(invalid());
        }
        temporary
            .persist(identity.path.join(FILE_NAME))
            .map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(&identity.path)?.sync_all()?;
        Ok(envelope.registry.into_snapshot())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_empty_and_revision_guarded_reopen() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        assert_eq!(store.load().unwrap().revision(), 0);
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
        let state = store
            .register(0, "main", ProviderKind::OpenAi, "Main account")
            .unwrap();
        assert_eq!(state.revision(), 1);
        assert_eq!(
            state.profiles()[0].status(),
            ProviderProfileStatus::Disconnected
        );
        assert!(
            store
                .register(0, "other", ProviderKind::Gemini, "Other")
                .is_err()
        );
        assert!(
            store
                .register(1, "main", ProviderKind::Local, "Duplicate")
                .is_err()
        );
        assert_eq!(
            ProviderProfileStore::new(root.path()).load().unwrap(),
            state
        );
        assert_eq!(store.remove(1, "main").unwrap().revision(), 2);
        assert!(store.load().unwrap().profiles().is_empty());
    }
    #[test]
    fn concurrent_same_revision_one_commit() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        let successes = std::thread::scope(|s| {
            let jobs = (0..8)
                .map(|i| {
                    let store = &store;
                    s.spawn(move || {
                        store
                            .register(0, &format!("profile-{i}"), ProviderKind::Local, "My local")
                            .is_ok()
                    })
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .filter_map(|j| j.join().ok())
                .filter(|x| *x)
                .count()
        });
        assert_eq!(successes, 1);
        assert_eq!(store.load().unwrap().profiles().len(), 1);
    }
    #[test]
    fn tampered_snapshot_and_missing_lock_never_repaired() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        store
            .register(0, "main", ProviderKind::Anthropic, "Main")
            .unwrap();
        let file = root.path().join(FILE_NAME);
        let original = fs::read(&file).unwrap();
        let mut disk: serde_json::Value = serde_json::from_slice(&original).unwrap();
        disk["registry"]["profiles"][0]["label"] = "Tampered".into();
        let changed = serde_json::to_vec(&disk).unwrap();
        fs::write(&file, &changed).unwrap();
        assert!(store.load().is_err());
        assert!(
            store
                .register(1, "second", ProviderKind::Local, "Local")
                .is_err()
        );
        assert_eq!(fs::read(&file).unwrap(), changed);
        fs::write(&file, &original).unwrap();
        fs::remove_file(root.path().join(LOCK)).unwrap();
        assert!(store.load().is_err());
        assert!(store.remove(1, "main").is_err());
        assert!(!root.path().join(LOCK).exists());
        assert_eq!(fs::read(&file).unwrap(), original);
    }
    #[test]
    fn bounded_profiles_and_distinct_catalog_with_no_connection_fields() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        for i in 0..MAX_PROVIDER_PROFILES {
            let r = store
                .register(
                    i as u64,
                    &format!("profile-{i}"),
                    SUPPORTED_PROVIDERS[i % 6],
                    "Account label",
                )
                .unwrap();
            assert_eq!(r.revision(), i as u64 + 1);
            assert!(
                r.profiles()
                    .iter()
                    .all(|p| p.status() == ProviderProfileStatus::Disconnected)
            );
        }
        let before = fs::read(root.path().join(FILE_NAME)).unwrap();
        assert!(
            store
                .register(
                    MAX_PROVIDER_PROFILES as u64,
                    "extra",
                    ProviderKind::Custom,
                    "Extra"
                )
                .is_err()
        );
        assert_eq!(fs::read(root.path().join(FILE_NAME)).unwrap(), before);
        let value: serde_json::Value = serde_json::from_slice(&before).unwrap();
        for row in value["registry"]["profiles"].as_array().unwrap() {
            assert_eq!(row.as_object().unwrap().len(), 3);
        }
        let names = SUPPORTED_PROVIDERS.map(ProviderKind::display_name);
        assert_eq!(
            names,
            [
                "OpenAI",
                "Anthropic",
                "Gemini",
                "OpenRouter",
                "Local",
                "Custom"
            ]
        );
        assert!(!format!("{:?}", store.load().unwrap()).contains("Account label"));
    }
    #[cfg(unix)]
    #[test]
    fn permissive_or_aliased_store_is_rejected() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        store
            .register(0, "main", ProviderKind::Gemini, "Main")
            .unwrap();
        let file = root.path().join(FILE_NAME);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(store.load().is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        let alias = root.path().join("alias");
        fs::hard_link(&file, &alias).unwrap();
        assert!(store.load().is_err());
        fs::remove_file(&alias).unwrap();
        fs::rename(&file, &alias).unwrap();
        symlink(&alias, &file).unwrap();
        assert!(store.load().is_err());
        assert!(store.remove(1, "main").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn android_files_dir_permission_exception_is_exact_and_host_unchanged() {
        assert!(root_permissions_ok(0o700, 100, 100, 100, 100, false));
        assert!(root_permissions_ok(0o755, 100, 200, 100, 300, false));
        assert!(!root_permissions_ok(0o771, 100, 100, 100, 100, false));
        assert!(root_permissions_ok(0o771, 100, 100, 100, 100, true));
        assert!(!root_permissions_ok(0o771, 100, 200, 100, 200, true));
        assert!(!root_permissions_ok(0o771, 100, 100, 100, 200, true));
        assert!(!root_permissions_ok(0o771, 100, 100, 200, 100, true));
        assert!(!root_permissions_ok(0o1771, 100, 100, 100, 100, true));
        assert!(!root_permissions_ok(0o775, 100, 100, 100, 100, true));
    }
    #[test]
    fn embedded_token_shapes_rejected_and_descriptive_ascii_accepted() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        for (id, label) in [
            ("agent-sk-fixture", "Description"),
            ("main", "Label ghU_fixture"),
            ("main", "Label ghs_fixture"),
            ("main", "label-xapp-fixture"),
            ("main", "prefix_xoxs-fixture"),
            ("main", "label api key fixture"),
            ("main", "token_fixture"),
            ("main", "password_fixture"),
            ("main", "Label-JWT-eyJfixture"),
            ("main", "Review \u{202e} unsafe"),
        ] {
            assert!(
                store.register(0, id, ProviderKind::Custom, label).is_err(),
                "{label}"
            );
        }
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        let result = store
            .register(0, "review-team", ProviderKind::OpenAi, "Review Team 2")
            .unwrap();
        assert_eq!(result.profiles()[0].label(), "Review Team 2");
        assert_eq!(store.load().unwrap(), result);
    }
    #[test]
    fn newly_flagged_legacy_record_preserved_until_explicit_removal() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        // W1 allowed embedded prefixes. Construct a historical record using
        // the unchanged envelope; do not create it through the stricter API.
        let registry = Registry {
            revision: 1,
            profiles: vec![ProfileData {
                id: "old-ghu_fixture".into(),
                provider: ProviderKind::Local,
                label: "Old label".into(),
            }],
        };
        let envelope = Envelope {
            version: 1,
            checksum: registry.checksum().unwrap(),
            registry,
        };
        let lock = write_lock(root.path()).unwrap();
        let mut temp = tempfile::NamedTempFile::new_in(root.path()).unwrap();
        serde_json::to_writer(&mut temp, &envelope).unwrap();
        temp.persist(root.path().join(FILE_NAME)).unwrap();
        drop(lock);
        let original = fs::read(root.path().join(FILE_NAME)).unwrap();
        assert_eq!(store.load().unwrap().profiles()[0].id(), "old-ghu_fixture");
        assert!(
            store
                .register(1, "new-ghu_fixture", ProviderKind::Local, "New label")
                .is_err()
        );
        assert_eq!(fs::read(root.path().join(FILE_NAME)).unwrap(), original);
        assert!(
            store
                .remove(1, "old-ghu_fixture")
                .unwrap()
                .profiles()
                .is_empty()
        );
    }
    #[test]
    fn malformed_or_credential_shaped_labels_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let store = ProviderProfileStore::new(root.path());
        for label in [
            "http://example.test",
            "sk-test-123",
            "Bearer abc",
            "a\n",
            "  Main",
            "A  B",
            "ghp_fake",
            "0123456789abcdef0123456789abcdef",
        ] {
            assert!(
                store
                    .register(0, "main", ProviderKind::Custom, label)
                    .is_err(),
                "{label:?}"
            );
        }
        assert!(
            store
                .register(0, "sk-test", ProviderKind::OpenAi, "Main")
                .is_err()
        );
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
}
