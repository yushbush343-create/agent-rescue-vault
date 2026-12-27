//! Private MAC for an explicitly approved Git-object snapshot copy. The public
//! repository/branch labels describe the selected source, not independent
//! proof of remote origin, authorship, current tip, or provider observation.
use crate::{
    RescueError, Result,
    git_note_review::{ApprovedGitNote, GitNoteOrigin, GitNoteSource},
    git_remote::public_github_endpoint,
    memory_library::validate_source_path,
    open_regular,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const KEY_FILE: &str = ".memory-git-key";
type Key = [u8; 32];

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredOrigin {
    #[default]
    LocalSnapshot,
    PublicGitHubShallowFetch,
}
impl StoredOrigin {
    fn tag(self) -> &'static [u8] {
        match self {
            Self::LocalSnapshot => b"local_snapshot",
            Self::PublicGitHubShallowFetch => b"public_git_hub_shallow_fetch",
        }
    }
}
impl From<GitNoteOrigin> for StoredOrigin {
    fn from(origin: GitNoteOrigin) -> Self {
        match origin {
            GitNoteOrigin::LocalSnapshot => Self::LocalSnapshot,
            GitNoteOrigin::PublicGitHubShallowFetch => Self::PublicGitHubShallowFetch,
        }
    }
}
impl From<StoredOrigin> for GitNoteOrigin {
    fn from(origin: StoredOrigin) -> Self {
        match origin {
            StoredOrigin::LocalSnapshot => Self::LocalSnapshot,
            StoredOrigin::PublicGitHubShallowFetch => Self::PublicGitHubShallowFetch,
        }
    }
}
const fn legacy_version() -> u8 {
    1
}
fn is_legacy_version(version: &u8) -> bool {
    *version == 1
}

/// Reviewed Git source labels and object identity. Only the library's
/// validated note/summary getters confer evidence; standalone metadata is
/// not an attestation and is never a filesystem path or network destination.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitSnapshotSource {
    #[serde(default)]
    origin: StoredOrigin,
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    root_tree_id: String,
    path: String,
    blob_id: String,
}
impl GitSnapshotSource {
    /// Historical evidence of how this reviewed artifact was obtained, not a
    /// guarantee that the branch still points at this commit. Legacy copies
    /// are local snapshots with unattested repository/branch labels.
    pub fn origin(&self) -> GitNoteOrigin {
        self.origin.into()
    }
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn repo(&self) -> &str {
        &self.repo
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn commit_id(&self) -> &str {
        &self.commit_id
    }
    pub fn root_tree_id(&self) -> &str {
        &self.root_tree_id
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn blob_id(&self) -> &str {
        &self.blob_id
    }

    fn from_review(source: &GitNoteSource) -> Self {
        Self {
            origin: source.origin().into(),
            owner: source.owner().to_owned(),
            repo: source.repo().to_owned(),
            branch: source.branch().to_owned(),
            commit_id: source.commit_id().to_owned(),
            root_tree_id: source.root_tree_id().to_owned(),
            path: source.path().to_owned(),
            blob_id: source.blob_id().to_owned(),
        }
    }
    fn validate(&self, path: &str, body: &str) -> Result<()> {
        public_github_endpoint(&self.owner, &self.repo).map_err(|_| invalid())?;
        if self.path != path
            || validate_source_path(path).is_err()
            || self.branch.is_empty()
            || self.branch.len() > 245
            || !self.branch.is_ascii()
            || self.branch.chars().any(char::is_control)
            || gix_validate::reference::name(
                format!("refs/heads/{}", self.branch).as_bytes().into(),
            )
            .is_err()
            || [&self.commit_id, &self.root_tree_id, &self.blob_id]
                .iter()
                .any(|s| !valid_oid(s))
        {
            return Err(invalid());
        }
        // Recheck exact Git blob bytes as well as local evidence integrity.
        let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
        hasher.update(format!("blob {}\0", body.len()).as_bytes());
        hasher.update(body.as_bytes());
        if hasher.try_finalize().map_err(|_| invalid())?.to_string() != self.blob_id {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GitEvidence {
    #[serde(default = "legacy_version", skip_serializing_if = "is_legacy_version")]
    version: u8,
    source: GitSnapshotSource,
    binding: String,
}
impl GitEvidence {
    pub(crate) fn prepare(key: &Key, note_id: u64, approved: &ApprovedGitNote) -> Result<Self> {
        let source = GitSnapshotSource::from_review(approved.source());
        source.validate(source.path(), approved.body())?;
        let mut evidence = Self {
            version: 2,
            source,
            binding: String::new(),
        };
        evidence.binding = evidence.current_binding(key, note_id, approved.body());
        Ok(evidence)
    }
    pub(crate) fn source(&self) -> &GitSnapshotSource {
        &self.source
    }
    fn current_binding(&self, key: &Key, id: u64, body: &str) -> String {
        let mut hasher = blake3::Hasher::new_keyed(key);
        if self.version == 1 {
            hasher.update(b"agent-rescue/git-object-snapshot-copy/v1\0");
        } else {
            hasher.update(b"agent-rescue/git-object-snapshot-copy/v2\0");
            let tag = self.source.origin.tag();
            hasher.update(&(tag.len() as u64).to_le_bytes());
            hasher.update(tag);
        }
        for field in [
            id.to_le_bytes().as_slice(),
            self.source.owner.as_bytes(),
            self.source.repo.as_bytes(),
            self.source.branch.as_bytes(),
            self.source.commit_id.as_bytes(),
            self.source.root_tree_id.as_bytes(),
            self.source.path.as_bytes(),
            self.source.blob_id.as_bytes(),
            body.as_bytes(),
        ] {
            hasher.update(&(field.len() as u64).to_le_bytes());
            hasher.update(field);
        }
        hasher.finalize().to_hex().to_string()
    }
    pub(crate) fn verify(&self, key: &Key, id: u64, path: &str, body: &str) -> Result<()> {
        self.source.validate(path, body)?;
        if !matches!(self.version, 1 | 2)
            || (self.version == 1 && self.source.origin != StoredOrigin::LocalSnapshot)
            || id == 0
            || self.binding.len() != 64
            || self.binding != self.current_binding(key, id, body)
        {
            return Err(invalid());
        }
        Ok(())
    }
}
fn valid_oid(oid: &str) -> bool {
    oid.len() == 40
        && !oid.bytes().all(|b| b == b'0')
        && oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn invalid() -> RescueError {
    RescueError::Invalid("invalid Git snapshot note evidence")
}

fn read_key(root: &Path) -> Result<Key> {
    let file = open_regular(OpenOptions::new().read(true), &root.join(KEY_FILE))?;
    let metadata = file.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 || metadata.mode() & 0o077 != 0 {
            return Err(invalid());
        }
    }
    if metadata.len() != 32 {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(33).read_to_end(&mut bytes)?;
    bytes.try_into().map_err(|_| invalid())
}
/// Caller must hold the existing library lock and have validated any preceding
/// snapshot including all extant evidence before creating a new private key.
pub(crate) fn load_or_create_key(root: &Path) -> Result<Key> {
    match read_key(root) {
        Ok(key) => Ok(key),
        Err(RescueError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut key = [0; 32];
            getrandom::fill(&mut key).map_err(|_| invalid())?;
            let mut file = tempfile::NamedTempFile::new_in(root)?;
            file.write_all(&key)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(root.join(KEY_FILE))
                .map_err(|e| e.error)?;
            #[cfg(unix)]
            fs::File::open(root)?.sync_all()?;
            Ok(key)
        }
        Err(error) => Err(error),
    }
}
pub(crate) fn load_key(root: &Path) -> Result<Key> {
    read_key(root).map_err(|_| invalid())
}

/// A credentialed, exact historical snapshot read by the bounded adapter.
/// This is not a claim of repository privacy, token permissions, account
/// ownership, live ref freshness or permission to share/push.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthenticatedGitCopyOrigin {
    AuthenticatedShallowRead,
}

/// Private source metadata remains distinct from ordinary local/public Git
/// evidence. Only validated library note/summary getters confer provenance.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatedGitSnapshotSource {
    origin: AuthenticatedGitCopyOrigin,
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    root_tree_id: String,
    path: String,
    blob_id: String,
}
impl AuthenticatedGitSnapshotSource {
    pub fn origin(&self) -> AuthenticatedGitCopyOrigin {
        self.origin
    }
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn repo(&self) -> &str {
        &self.repo
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn commit_id(&self) -> &str {
        &self.commit_id
    }
    pub fn root_tree_id(&self) -> &str {
        &self.root_tree_id
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn blob_id(&self) -> &str {
        &self.blob_id
    }

    #[cfg(feature = "authenticated-git")]
    pub(crate) fn from_approved(
        note: &crate::git_authenticated_transport::ApprovedAuthenticatedGitNote,
    ) -> Result<Self> {
        let source = Self {
            origin: AuthenticatedGitCopyOrigin::AuthenticatedShallowRead,
            owner: note.owner().to_owned(),
            repo: note.repo().to_owned(),
            branch: note.branch().to_owned(),
            commit_id: note.commit_id().to_owned(),
            root_tree_id: note.root_tree_id().to_owned(),
            path: note.path().to_owned(),
            blob_id: note.blob_id().to_owned(),
        };
        source.validate(note.path(), note.body())?;
        Ok(source)
    }
    fn validate(&self, path: &str, body: &str) -> Result<()> {
        public_github_endpoint(&self.owner, &self.repo).map_err(|_| invalid_auth())?;
        if self.path != path
            || validate_source_path(path).is_err()
            || self.branch.is_empty()
            || self.branch.len() > 245
            || !self.branch.is_ascii()
            || self.branch.chars().any(char::is_control)
            || gix_validate::reference::name(
                format!("refs/heads/{}", self.branch).as_bytes().into(),
            )
            .is_err()
            || [&self.commit_id, &self.root_tree_id, &self.blob_id]
                .iter()
                .any(|s| !valid_oid(s))
            || [&self.owner, &self.repo, &self.branch, &self.path]
                .iter()
                .any(|s| crate::git_remote::is_credential_shaped_git_label(s))
        {
            return Err(invalid_auth());
        }
        let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
        hasher.update(format!("blob {}\0", body.len()).as_bytes());
        hasher.update(body.as_bytes());
        if hasher
            .try_finalize()
            .map_err(|_| invalid_auth())?
            .to_string()
            != self.blob_id
        {
            return Err(invalid_auth());
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthenticatedGitEvidence {
    version: u8,
    source: AuthenticatedGitSnapshotSource,
    binding: String,
}
impl AuthenticatedGitEvidence {
    #[cfg(feature = "authenticated-git")]
    pub(crate) fn prepare(
        key: &Key,
        note_id: u64,
        approved: &crate::git_authenticated_transport::ApprovedAuthenticatedGitNote,
    ) -> Result<Self> {
        let source = AuthenticatedGitSnapshotSource::from_approved(approved)?;
        let mut evidence = Self {
            version: 3,
            source,
            binding: String::new(),
        };
        evidence.binding = evidence.current_binding(key, note_id, approved.body());
        Ok(evidence)
    }
    pub(crate) fn source(&self) -> &AuthenticatedGitSnapshotSource {
        &self.source
    }
    fn current_binding(&self, key: &Key, id: u64, body: &str) -> String {
        let mut hash = blake3::Hasher::new_keyed(key);
        hash.update(b"agent-rescue/authenticated-git-snapshot-copy/v3\0");
        for field in [
            id.to_le_bytes().as_slice(),
            b"authenticated_shallow_read",
            self.source.owner.as_bytes(),
            self.source.repo.as_bytes(),
            self.source.branch.as_bytes(),
            self.source.commit_id.as_bytes(),
            self.source.root_tree_id.as_bytes(),
            self.source.path.as_bytes(),
            self.source.blob_id.as_bytes(),
            body.as_bytes(),
        ] {
            hash.update(&(field.len() as u64).to_le_bytes());
            hash.update(field);
        }
        hash.finalize().to_hex().to_string()
    }
    pub(crate) fn verify(&self, key: &Key, id: u64, path: &str, body: &str) -> Result<()> {
        self.source.validate(path, body)?;
        if self.version != 3
            || id == 0
            || self.binding.len() != 64
            || self.binding != self.current_binding(key, id, body)
        {
            return Err(invalid_auth());
        }
        Ok(())
    }
}
fn invalid_auth() -> RescueError {
    RescueError::Invalid("invalid authenticated Git snapshot copy evidence")
}

#[cfg(test)]
mod persisted_authenticated_copy_tests {
    use super::*;
    use crate::{
        memory_library::{MemoryLibrary, TitleResolution},
        memory_note_export::review_private_note_export,
    };

    /// A synthetic persisted v3 record exercises the same reader in both
    /// build configurations. It is NOT an authenticated transport fixture:
    /// feature-on tests separately exercise the sealed adapter import path.
    #[test]
    fn persisted_authenticated_copy_remains_restricted_during_local_navigation() {
        let dir = tempfile::tempdir().unwrap();
        let key = load_or_create_key(dir.path()).unwrap();
        let body = "# Retained private note\n[[Local]]\nfixture-only text\n";
        let mut blob = gix_hash::hasher(gix_hash::Kind::Sha1);
        blob.update(format!("blob {}\0", body.len()).as_bytes());
        blob.update(body.as_bytes());
        let mut evidence = AuthenticatedGitEvidence {
            version: 3,
            source: AuthenticatedGitSnapshotSource {
                origin: AuthenticatedGitCopyOrigin::AuthenticatedShallowRead,
                owner: "fixture-owner".into(),
                repo: "fixture-repo".into(),
                branch: "main".into(),
                commit_id: "1".repeat(40),
                root_tree_id: "2".repeat(40),
                path: "Private.md".into(),
                blob_id: blob.try_finalize().unwrap().to_string(),
            },
            binding: String::new(),
        };
        evidence.binding = evidence.current_binding(&key, 1, body);
        let mut snapshot = serde_json::json!({
            "version": 1, "next_id": 2, "notes": [{
                "id": 1, "body": body, "source_path": "Private.md",
                "authenticated_restricted": true,
                "authenticated_git_evidence": evidence,
            }]
        });
        let path = dir.path().join(".memory-library.json");
        let mut fixture = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        serde_json::to_writer(&mut fixture, &snapshot).unwrap();
        fixture.persist(&path).unwrap();

        let lib = MemoryLibrary::new(dir.path());
        let local = lib.import(b"# Local\n[[Private.md]]\n").unwrap().0;
        let before = fs::read(&path).unwrap();
        let note = lib.get(1).unwrap();
        assert_eq!(note.body, body);
        assert_eq!(
            note.authenticated_git_source().unwrap().origin(),
            AuthenticatedGitCopyOrigin::AuthenticatedShallowRead
        );
        assert!(note.git_source().is_none() && !note.provider_verified());
        assert_eq!(lib.search("fixture-only text").unwrap()[0].id, 1);
        assert!(
            lib.search("Private.md").unwrap()[0]
                .authenticated_git_source()
                .is_some()
        );
        assert!(lib.links(local).unwrap().links[0].resolution == TitleResolution::Resolved(1));
        assert!(lib.links(1).unwrap().links[0].resolution == TitleResolution::Resolved(local));
        assert_eq!(lib.backlinks(1).unwrap()[0].id, local);
        assert!(
            lib.backlinks(local).unwrap()[0]
                .authenticated_git_source()
                .is_some()
        );
        assert!(!lib.compare(1, local).unwrap().exact_equal);
        assert!(lib.set_project_link(1, "project", false, true).is_err());
        assert!(lib.context_notes("project", &[1]).is_err());
        assert!(lib.project_notes_snapshot("project").unwrap().1.is_empty());
        assert!(review_private_note_export(&lib, 1).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);

        let manual = lib
            .import_at_path(body.as_bytes(), Some("Private.md"))
            .unwrap()
            .0;
        assert_ne!(manual, 1);
        assert!(
            lib.get(manual)
                .unwrap()
                .authenticated_git_source()
                .is_none()
        );
        assert!(lib.compare(1, manual).unwrap().exact_equal);
        assert!(
            lib.links(local).unwrap().links[0].resolution
                == TitleResolution::Ambiguous(vec![1, manual])
        );

        // A corrupted persistent binding must fail closed for every local
        // reader, rather than silently treating the restricted note as manual.
        snapshot["notes"][0]["authenticated_git_evidence"]["binding"] =
            serde_json::Value::String("0".repeat(64));
        fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        assert!(lib.list().is_err());
        assert!(lib.get(1).is_err());
        assert!(lib.search("fixture-only text").is_err());
        assert!(lib.links(1).is_err());
        assert!(lib.backlinks(1).is_err());
        assert!(lib.compare(1, 2).is_err());
        assert!(
            lib.import_at_path(body.as_bytes(), Some("Private.md"))
                .is_err()
        );
    }
}
