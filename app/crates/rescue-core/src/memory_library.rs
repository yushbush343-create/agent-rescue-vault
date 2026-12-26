//! User-selected Markdown copies in app-private storage; no source URI or Git sync.
pub use crate::memory_git_evidence::GitSnapshotSource;
use crate::{
    RescueError, Result,
    git_note_review::ApprovedGitNote,
    memory_git_evidence::{self, GitEvidence},
    memory_provider::{self, ProviderEvidence},
    open_regular,
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
pub const MAX_NOTES: usize = 16;
pub const MAX_NOTE_BYTES: usize = 64 * 1024;
const MAX_TOTAL_BYTES: usize = 1024 * 1024;
const MAX_STORE_BYTES: usize = 8 * 1024 * 1024;
const SNAPSHOT: &str = ".memory-library.json";
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryNote {
    pub id: u64,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider_evidence: Option<ProviderEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    git_evidence: Option<GitEvidence>,
    #[serde(skip)]
    verified_copy: Option<blake3::Hash>,
}
#[derive(Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: u64,
    pub title: String,
    pub byte_count: usize,
    pub source_path: Option<String>,
    pub project_ids: Vec<String>,
    /// Verified at the local snapshot boundary, not a live source check.
    pub provider_verified: bool,
    git_source: Option<GitSnapshotSource>,
}
impl NoteSummary {
    /// Local Git object snapshot evidence; source labels are user-selected,
    /// not an independently authenticated remote repository identity.
    pub fn git_source(&self) -> Option<&GitSnapshotSource> {
        self.git_source.as_ref()
    }
}
impl LibraryNote {
    fn copy_digest(&self) -> blake3::Hash {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&self.id.to_le_bytes());
        let path = self.source_path.as_deref().unwrap_or("");
        hasher.update(&(path.len() as u64).to_le_bytes());
        hasher.update(path.as_bytes());
        hasher.update(self.body.as_bytes());
        hasher.finalize()
    }
    /// True only for an unchanged object returned by a validated library,
    /// not for raw deserialization or arbitrary externally supplied metadata.
    pub fn provider_verified(&self) -> bool {
        self.provider_evidence.is_some()
            && self.verified_copy.is_some_and(|h| h == self.copy_digest())
    }
    /// Git provenance is only exposed for an unchanged note from the
    /// validated app-private library, never raw external deserialization.
    pub fn git_source(&self) -> Option<&GitSnapshotSource> {
        if self.verified_copy.is_some_and(|h| h == self.copy_digest()) {
            self.git_evidence.as_ref().map(GitEvidence::source)
        } else {
            None
        }
    }
    pub fn same_provider_vault(&self, other: &Self) -> bool {
        self.provider_verified()
            && other.provider_verified()
            && self
                .provider_evidence
                .as_ref()
                .zip(other.provider_evidence.as_ref())
                .is_some_and(|(a, b)| a.same_vault(b))
    }
    pub fn same_provider_document(&self, other: &Self) -> bool {
        self.provider_verified()
            && other.provider_verified()
            && self
                .provider_evidence
                .as_ref()
                .zip(other.provider_evidence.as_ref())
                .is_some_and(|(a, b)| a.same_document(b))
    }
    pub fn summary(&self) -> NoteSummary {
        let fallback = format!("Imported note {}", self.id);
        let title = self
            .body
            .trim_start_matches('\u{feff}')
            .lines()
            .find_map(|line| {
                line.trim_start()
                    .strip_prefix("# ")
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
            })
            .unwrap_or(&fallback)
            .chars()
            .take(160)
            .collect();
        NoteSummary {
            id: self.id,
            title,
            byte_count: self.body.len(),
            source_path: self.source_path.clone(),
            project_ids: self.project_ids.clone(),
            provider_verified: self.provider_verified(),
            git_source: self.git_source().cloned(),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    next_id: u64,
    notes: Vec<LibraryNote>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            version: 1,
            next_id: 1,
            notes: vec![],
        }
    }
}
fn validate_body(body: &str) -> Result<()> {
    if body.trim_start_matches('\u{feff}').trim().is_empty()
        || body.len() > MAX_NOTE_BYTES
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(RescueError::Invalid("invalid Markdown copy"));
    }
    Ok(())
}
/// A vault-relative label, never used for filesystem access in Rust.
pub fn validate_source_path(path: &str) -> Result<()> {
    if path.len() > 256 || !path.ends_with(".md") || path.split('/').any(|part| {
        part.is_empty() || part.starts_with('.') || part.trim() != part
            || part.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '[' | ']' | '|' | '#' | '?' | '*' | '<' | '>' | '"' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    }) {
        return Err(RescueError::Invalid("enter a vault-relative Markdown path, e.g. Plans/Note.md"));
    }
    Ok(())
}
impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.version != 1 || self.next_id == 0 || self.notes.len() > MAX_NOTES {
            return Err(RescueError::Invalid("memory snapshot version or quota"));
        }
        let mut last = 0;
        let mut total = 0;
        for n in &self.notes {
            validate_body(&n.body)?;
            if let Some(path) = &n.source_path {
                validate_source_path(path)?;
            }
            if (n.provider_evidence.is_some() || n.git_evidence.is_some())
                && n.source_path.is_none()
            {
                return Err(RescueError::Invalid("verified note requires a source path"));
            }
            if n.provider_evidence.is_some() && n.git_evidence.is_some() {
                return Err(RescueError::Invalid("conflicting note source evidence"));
            }
            if n.project_ids.len() > 16 || n.project_ids.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err(RescueError::Invalid(
                    "memory project link quota or ordering",
                ));
            }
            for id in &n.project_ids {
                crate::validate_id(id)?;
            }
            if n.id <= last || n.id >= self.next_id {
                return Err(RescueError::Invalid("memory note ID"));
            }
            last = n.id;
            total += n.body.len();
        }
        if total > MAX_TOTAL_BYTES {
            return Err(RescueError::Invalid("memory snapshot byte quota"));
        }
        Ok(())
    }
    fn verify_evidence(&mut self, root: &Path) -> Result<()> {
        if self
            .notes
            .iter()
            .any(|note| note.provider_evidence.is_some())
        {
            let key = memory_provider::load_key(root)?;
            for note in &mut self.notes {
                if let Some(evidence) = &note.provider_evidence {
                    let path = note.source_path.as_deref().ok_or(RescueError::Integrity)?;
                    evidence.verify(&key, note.id, path, &note.body)?;
                    note.verified_copy = Some(note.copy_digest());
                }
            }
        }
        if self.notes.iter().any(|note| note.git_evidence.is_some()) {
            let key = memory_git_evidence::load_key(root)?;
            for note in &mut self.notes {
                if let Some(evidence) = &note.git_evidence {
                    let path = note.source_path.as_deref().ok_or(RescueError::Integrity)?;
                    evidence.verify(&key, note.id, path, &note.body)?;
                    note.verified_copy = Some(note.copy_digest());
                }
            }
        }
        Ok(())
    }
}

/// Ephemeral, exact review of bytes supplied by the trusted platform's
/// active read-only selected-tree traversal. This is not provider
/// authentication, a live vault view, or permission to access a URI.
/// It cannot be deserialized or cloned, and committing consumes it.
pub struct ProviderImportReview {
    path: String,
    body: String,
    evidence: ProviderEvidence,
}
impl ProviderImportReview {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn markdown(&self) -> &str {
        &self.body
    }
}

/// Private in-memory identity; not serialized, exported or logged.
#[derive(PartialEq, Eq)]
pub(crate) struct ContextLibraryIdentity {
    canonical_root: PathBuf,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}
impl ContextLibraryIdentity {
    fn capture(root: &Path) -> Result<Self> {
        let metadata = fs::metadata(root)?;
        if !metadata.is_dir() {
            return Err(RescueError::Invalid("private memory root unavailable"));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            canonical_root: root.to_owned(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
        })
    }
}
pub struct MemoryLibrary {
    root: PathBuf,
}
impl MemoryLibrary {
    /// Trust only the app's own private directory, not a provider path.
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    fn checked_root(&self) -> Result<PathBuf> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(RescueError::Invalid("memory root must be a directory"));
        }
        Ok(fs::canonicalize(&self.root)?)
    }
    fn lock(&self, root: &Path) -> Result<fs::File> {
        let file = open_regular(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
            &root.join(".memory-library.lock"),
        )?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if file.metadata()?.nlink() != 1 {
                return Err(RescueError::Invalid("memory lock hard link"));
            }
        }
        FileExt::lock_exclusive(&file)?;
        Ok(file)
    }
    fn load(&self, root: &Path) -> Result<Snapshot> {
        let file = match open_regular(fs::OpenOptions::new().read(true), &root.join(SNAPSHOT)) {
            Ok(f) => f,
            Err(RescueError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Snapshot::default());
            }
            Err(e) => return Err(e),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if file.metadata()?.nlink() != 1 {
                return Err(RescueError::Invalid("memory snapshot hard link"));
            }
        }
        let mut bytes = Vec::new();
        file.take(MAX_STORE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_STORE_BYTES {
            return Err(RescueError::Invalid("memory storage byte quota"));
        }
        let mut s: Snapshot = serde_json::from_slice(&bytes)?;
        s.validate()?;
        s.verify_evidence(root)?;
        Ok(s)
    }
    fn save(&self, root: &Path, s: &Snapshot) -> Result<()> {
        s.validate()?;
        // Validate evidence before any persisted mutation; project tags and
        // removal are orthogonal to the immutable reviewed path and bytes.
        if s.notes.iter().any(|note| note.provider_evidence.is_some()) {
            let key = memory_provider::load_key(root)?;
            for note in &s.notes {
                if let Some(evidence) = &note.provider_evidence {
                    evidence.verify(
                        &key,
                        note.id,
                        note.source_path.as_deref().ok_or(RescueError::Integrity)?,
                        &note.body,
                    )?;
                }
            }
        }
        if s.notes.iter().any(|note| note.git_evidence.is_some()) {
            let key = memory_git_evidence::load_key(root)?;
            for note in &s.notes {
                if let Some(evidence) = &note.git_evidence {
                    evidence.verify(
                        &key,
                        note.id,
                        note.source_path.as_deref().ok_or(RescueError::Integrity)?,
                        &note.body,
                    )?;
                }
            }
        }
        let bytes = serde_json::to_vec(s)?;
        if bytes.len() > MAX_STORE_BYTES {
            return Err(RescueError::Invalid("memory storage byte quota"));
        }
        let mut t = tempfile::NamedTempFile::new_in(root)?;
        t.write_all(&bytes)?;
        t.as_file().sync_all()?;
        t.persist(root.join(SNAPSHOT)).map_err(|e| e.error)?;
        #[cfg(unix)]
        fs::File::open(root)?.sync_all()?;
        Ok(())
    }
    /// Exact duplicates return the same stable ID and false (no write).
    pub fn import(&self, bytes: &[u8]) -> Result<(u64, bool)> {
        self.import_at_path(bytes, None)
    }
    pub fn import_at_path(&self, bytes: &[u8], source_path: Option<&str>) -> Result<(u64, bool)> {
        if let Some(path) = source_path {
            validate_source_path(path)?;
        }
        if bytes.len() > MAX_NOTE_BYTES {
            return Err(RescueError::Invalid("memory note byte quota"));
        }
        let body = std::str::from_utf8(bytes)
            .map_err(|_| RescueError::Invalid("Markdown copy must be UTF-8"))?;
        validate_body(body)?;
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut s = self.load(&root)?;
        if let Some(n) = s.notes.iter().find(|n| {
            n.provider_evidence.is_none()
                && n.git_evidence.is_none()
                && n.body == body
                && n.source_path.as_deref() == source_path
        }) {
            return Ok((n.id, false));
        }
        let id = s.next_id;
        s.next_id = s
            .next_id
            .checked_add(1)
            .ok_or(RescueError::Invalid("memory note ID overflow"))?;
        s.notes.push(LibraryNote {
            id,
            body: body.into(),
            source_path: source_path.map(str::to_owned),
            project_ids: Vec::new(),
            provider_evidence: None,
            git_evidence: None,
            verified_copy: None,
        });
        self.save(&root, &s)?;
        Ok((id, true))
    }
    /// Only the active trusted platform callback may supply provider-relative
    /// identity. Do not invoke this with user-entered IDs or arbitrary URIs.
    /// Validates and retains the exact note for explicit user review; does not
    /// import the note or persist any provider identifiers.
    pub fn prepare_provider_import(
        &self,
        authority: &str,
        root_id: &str,
        document_id: &str,
        relative_path: &str,
        bytes: &[u8],
    ) -> Result<ProviderImportReview> {
        validate_source_path(relative_path)?;
        if relative_path.split('/').count() > 16 || bytes.len() > MAX_NOTE_BYTES {
            return Err(RescueError::Invalid("provider note path or byte quota"));
        }
        let body = std::str::from_utf8(bytes)
            .map_err(|_| RescueError::Invalid("Markdown copy must be UTF-8"))?;
        validate_body(body)?;
        memory_provider::validate_ids(authority, root_id, document_id)?;
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        // Existing verified notes must validate before a key can be created.
        self.load(&root)?;
        let key = memory_provider::load_or_create_key(&root)?;
        let evidence =
            ProviderEvidence::prepare(&key, authority, root_id, document_id, relative_path, body)?;
        Ok(ProviderImportReview {
            path: relative_path.to_owned(),
            body: body.to_owned(),
            evidence,
        })
    }

    /// Caller must verify active session/review approval, then consume the
    /// exact reviewed copy. Never rereads or writes the original document.
    pub fn commit_provider_import(&self, mut review: ProviderImportReview) -> Result<(u64, bool)> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut s = self.load(&root)?;
        let key = memory_provider::load_key(&root)?;
        review
            .evidence
            .verify(&key, 0, &review.path, &review.body)?;
        if let Some(existing) = s.notes.iter().find(|note| {
            note.body == review.body
                && note.source_path.as_deref() == Some(review.path.as_str())
                && note
                    .provider_evidence
                    .as_ref()
                    .is_some_and(|e| e.same_document(&review.evidence))
        }) {
            return Ok((existing.id, false));
        }
        let id = s.next_id;
        s.next_id = id
            .checked_add(1)
            .ok_or(RescueError::Invalid("memory note ID overflow"))?;
        review.evidence.bind(&key, id, &review.path, &review.body);
        s.notes.push(LibraryNote {
            id,
            body: review.body,
            source_path: Some(review.path),
            project_ids: Vec::new(),
            provider_evidence: Some(review.evidence),
            git_evidence: None,
            verified_copy: None,
        });
        self.save(&root, &s)?;
        Ok((id, true))
    }

    /// Import only a consumed, explicitly approved Git snapshot artifact.
    /// No remote read or source write occurs. Labels are part of copy identity,
    /// not an independently attested origin. Project associations remain empty.
    /// MAC protects evidence itself, not the whole legacy snapshot: removing
    /// every evidence field can downgrade to manual but cannot forge provenance.
    pub fn import_approved_git_note(&self, approved: ApprovedGitNote) -> Result<(u64, bool)> {
        validate_body(approved.body())?;
        validate_source_path(approved.source().path())?;
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut snapshot = self.load(&root)?;
        if let Some(existing) = snapshot.notes.iter().find(|note| {
            note.body == approved.body()
                && note.git_source().is_some_and(|source| {
                    source.origin() == approved.source().origin()
                        && source.owner() == approved.source().owner()
                        && source.repo() == approved.source().repo()
                        && source.branch() == approved.source().branch()
                        && source.commit_id() == approved.source().commit_id()
                        && source.root_tree_id() == approved.source().root_tree_id()
                        && source.path() == approved.source().path()
                        && source.blob_id() == approved.source().blob_id()
                })
        }) {
            return Ok((existing.id, false));
        }
        if snapshot.notes.len() >= MAX_NOTES {
            return Err(RescueError::Invalid("memory snapshot note quota"));
        }
        let id = snapshot.next_id;
        snapshot.next_id = id
            .checked_add(1)
            .ok_or(RescueError::Invalid("memory note ID overflow"))?;
        let key = memory_git_evidence::load_or_create_key(&root)?;
        let evidence = GitEvidence::prepare(&key, id, &approved)?;
        snapshot.notes.push(LibraryNote {
            id,
            body: approved.body().to_owned(),
            source_path: Some(approved.source().path().to_owned()),
            project_ids: Vec::new(),
            provider_evidence: None,
            git_evidence: Some(evidence),
            verified_copy: None,
        });
        self.save(&root, &snapshot)?;
        Ok((id, true))
    }

    /// Associate a private copy with a project identifier, not a file path.
    /// Caller must verify project existence; expected state prevents stale toggles.
    pub fn set_project_link(
        &self,
        note_id: u64,
        project_id: &str,
        expected: bool,
        desired: bool,
    ) -> Result<()> {
        crate::validate_id(project_id)?;
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut snapshot = self.load(&root)?;
        let note = snapshot
            .notes
            .iter_mut()
            .find(|n| n.id == note_id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        let position = note
            .project_ids
            .binary_search_by(|id| id.as_str().cmp(project_id));
        if position.is_ok() != expected {
            return Err(RescueError::Invalid("project link changed; reopen note"));
        }
        if expected == desired {
            return Ok(());
        }
        match position {
            Ok(i) => {
                note.project_ids.remove(i);
            }
            Err(i) => {
                if note.project_ids.len() >= 16 {
                    return Err(RescueError::Invalid("note project link limit"));
                }
                note.project_ids.insert(i, project_id.to_owned());
            }
        }
        self.save(&root, &snapshot)
    }
    pub fn list(&self) -> Result<Vec<NoteSummary>> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        Ok(self
            .load(&root)?
            .notes
            .iter()
            .map(LibraryNote::summary)
            .collect())
    }
    pub fn get(&self, id: u64) -> Result<LibraryNote> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        self.load(&root)?
            .notes
            .into_iter()
            .find(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))
    }
    /// Capture one explicitly selected note and private library identity
    /// against the same validated locked snapshot, without exposing the root.
    pub(crate) fn private_note_snapshot(
        &self,
        id: u64,
    ) -> Result<(ContextLibraryIdentity, LibraryNote)> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let identity = ContextLibraryIdentity::capture(&root)?;
        let note = self
            .load(&root)?
            .notes
            .into_iter()
            .find(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        if ContextLibraryIdentity::capture(&root)? != identity {
            return Err(RescueError::Invalid("private memory root changed"));
        }
        Ok((identity, note))
    }

    /// Bounded private project-copy catalog for a scope review. Absence in
    /// this local catalog does not establish absence at the source provider.
    pub(crate) fn project_notes_snapshot(
        &self,
        project_id: &str,
    ) -> Result<(ContextLibraryIdentity, Vec<LibraryNote>)> {
        crate::validate_id(project_id)?;
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let identity = ContextLibraryIdentity::capture(&root)?;
        let notes = self
            .load(&root)?
            .notes
            .into_iter()
            .filter(|note| note.project_ids.iter().any(|id| id == project_id))
            .collect();
        if ContextLibraryIdentity::capture(&root)? != identity {
            return Err(RescueError::Invalid("private memory root changed"));
        }
        Ok((identity, notes))
    }

    /// Resolve explicit context selections against one locked, validated snapshot.
    /// Caller validates the bounded, sorted, unique selection first.
    pub(crate) fn context_notes(
        &self,
        project_id: &str,
        ids: &[u64],
    ) -> Result<(ContextLibraryIdentity, Vec<LibraryNote>)> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let identity = ContextLibraryIdentity::capture(&root)?;
        let snapshot = self.load(&root)?;
        let notes = ids
            .iter()
            .map(|id| {
                let note =
                    snapshot
                        .notes
                        .iter()
                        .find(|n| n.id == *id)
                        .ok_or(RescueError::Invalid(
                            "selected context note no longer exists",
                        ))?;
                if !note.project_ids.iter().any(|id| id == project_id) {
                    return Err(RescueError::Invalid(
                        "selected note is not associated with project",
                    ));
                }
                Ok(note.clone())
            })
            .collect::<Result<Vec<_>>>()?;
        if ContextLibraryIdentity::capture(&root)? != identity {
            return Err(RescueError::Invalid("private memory root changed"));
        }
        Ok((identity, notes))
    }
    pub fn remove(&self, id: u64) -> Result<()> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut s = self.load(&root)?;
        let pos = s
            .notes
            .iter()
            .position(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        s.notes.remove(pos);
        self.save(&root, &s)
    }
    pub fn search(&self, query: &str) -> Result<Vec<NoteSummary>> {
        let query = query.trim();
        if query.is_empty() || query.len() > 256 || query.chars().any(char::is_control) {
            return Err(RescueError::Invalid("memory search query"));
        }
        let q = query.to_lowercase();
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let mut ranked = s
            .notes
            .iter()
            .filter_map(|n| {
                let summary = n.summary();
                let title = summary.title.to_lowercase();
                let rank = if title == q {
                    0
                } else if title.starts_with(&q) {
                    1
                } else if title.contains(&q) {
                    2
                } else if n
                    .source_path
                    .as_ref()
                    .is_some_and(|p| p.to_lowercase().contains(&q))
                {
                    3
                } else if n.body.to_lowercase().contains(&q) {
                    4
                } else {
                    return None;
                };
                Some((rank, summary))
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(rank, summary)| (*rank, summary.id));
        Ok(ranked.into_iter().map(|(_, summary)| summary).collect())
    }
}
#[derive(Clone, PartialEq, Eq)]
pub enum TitleResolution {
    Resolved(u64),
    Missing,
    Ambiguous(Vec<u64>),
}
#[derive(Clone, PartialEq, Eq)]
pub struct NoteLink {
    pub target: String,
    pub resolution: TitleResolution,
}
#[derive(Clone, PartialEq, Eq)]
pub struct LinkReport {
    pub links: Vec<NoteLink>,
    pub truncated: bool,
}
fn explicit_heading(body: &str) -> Option<&str> {
    body.trim_start_matches('\u{feff}')
        .lines()
        .find_map(|line| {
            line.trim_start()
                .strip_prefix("# ")
                .map(str::trim)
                .filter(|t| !t.is_empty())
        })
}
fn eligible_title(target: &str) -> bool {
    !target.is_empty() && target.len() <= 256 && !target.starts_with('.') && !target.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '[' | ']' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) && Path::new(target).extension().is_none()
}
fn title_links(body: &str) -> (Vec<String>, bool) {
    let mut links: Vec<String> = vec![];
    let mut truncated = false;
    let mut fenced: Option<&str> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if fenced == Some(marker) {
                fenced = None;
            } else if fenced.is_none() {
                fenced = Some(marker);
            }
            continue;
        }
        if fenced.is_some() {
            continue;
        }
        let mut start = 0;
        while let Some(at) = line[start..].find("[[") {
            let at = start + at;
            let inner_start = at + 2;
            let Some(end) = line[inner_start..].find("]]") else {
                break;
            };
            let end = inner_start + end;
            let raw = &line[inner_start..end];
            if let Some(nested) = raw.rfind("[[") {
                start = inner_start + nested;
                continue;
            }
            start = end + 2;
            if line[..at].ends_with('!') || line[..at].ends_with('\\') {
                continue;
            }
            let target = raw
                .split('|')
                .next()
                .unwrap_or("")
                .split('#')
                .next()
                .unwrap_or("")
                .trim();
            let accepted = if target.contains('/') || target.ends_with(".md") {
                let path = if target.ends_with(".md") {
                    target.to_owned()
                } else {
                    format!("{target}.md")
                };
                validate_source_path(&path).is_ok()
            } else {
                eligible_title(target)
            };
            if !accepted || links.iter().any(|l| l == target) {
                continue;
            }
            if links.len() == 64 {
                truncated = true;
                return (links, truncated);
            }
            links.push(target.into());
        }
    }
    (links, truncated)
}
fn resolve_title(s: &Snapshot, target: &str) -> TitleResolution {
    let qualified = target.contains('/') || target.ends_with(".md");
    let mut ids = Vec::new();
    for note in &s.notes {
        let matches = if qualified {
            note.source_path.as_deref().is_some_and(|path| {
                if target.ends_with(".md") {
                    path == target
                } else {
                    path.strip_suffix(".md") == Some(target)
                }
            })
        } else {
            explicit_heading(&note.body) == Some(target)
                || note
                    .source_path
                    .as_deref()
                    .and_then(|p| p.rsplit('/').next())
                    .and_then(|p| p.strip_suffix(".md"))
                    == Some(target)
        };
        if matches {
            ids.push(note.id);
        }
    }
    match ids.as_slice() {
        [] => TitleResolution::Missing,
        [id] => TitleResolution::Resolved(*id),
        _ => TitleResolution::Ambiguous(ids),
    }
}
impl MemoryLibrary {
    /// Resolve exact case-sensitive labels in local copies; never open filesystem paths or URLs.
    pub fn links(&self, id: u64) -> Result<LinkReport> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let note = s
            .notes
            .iter()
            .find(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        let (targets, truncated) = title_links(&note.body);
        let links = targets
            .into_iter()
            .map(|target| NoteLink {
                resolution: resolve_title(&s, &target),
                target,
            })
            .collect();
        Ok(LinkReport { links, truncated })
    }
    /// Return only unique, explicitly resolved references to this note.
    pub fn backlinks(&self, id: u64) -> Result<Vec<NoteSummary>> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        if !s.notes.iter().any(|n| n.id == id) {
            return Err(RescueError::Invalid("unknown memory note"));
        }
        Ok(s.notes
            .iter()
            .filter(|n| {
                n.id != id
                    && title_links(&n.body)
                        .0
                        .iter()
                        .any(|target| resolve_title(&s, target) == TitleResolution::Resolved(id))
            })
            .map(LibraryNote::summary)
            .collect())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteComparison {
    pub exact_equal: bool,
    pub left_lines: usize,
    pub right_lines: usize,
    pub common_prefix_lines: usize,
    pub common_suffix_lines: usize,
    pub left_changed_lines: usize,
    pub right_changed_lines: usize,
    pub left_possible_markers: usize,
    pub right_possible_markers: usize,
}
fn marker_count(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|line| {
            let line = line.trim_end_matches(['\r', '\n']);
            let Some(marker) = line.as_bytes().first().copied() else {
                return false;
            };
            if !matches!(marker, b'<' | b'|' | b'=' | b'>') {
                return false;
            }
            let width = line.as_bytes().iter().take_while(|c| **c == marker).count();
            if width < 7 {
                return false;
            }
            let rest = &line[width..];
            if marker == b'=' {
                rest.is_empty()
            } else {
                rest.is_empty() || rest.starts_with(' ')
            }
        })
        .count()
}
impl MemoryLibrary {
    /// Compare two selected private snapshots without writing or merging.
    /// The middle spans are not a minimal edit-distance diff.
    pub fn compare(&self, left_id: u64, right_id: u64) -> Result<NoteComparison> {
        if left_id == right_id {
            return Err(RescueError::Invalid("select two distinct copies"));
        }
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let left = s
            .notes
            .iter()
            .find(|n| n.id == left_id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        let right = s
            .notes
            .iter()
            .find(|n| n.id == right_id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        Ok(compare_bodies(&left.body, &right.body))
    }
}
fn compare_bodies(left: &str, right: &str) -> NoteComparison {
    let a: Vec<_> = left.split_inclusive('\n').collect();
    let b: Vec<_> = right.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    NoteComparison {
        exact_equal: left == right,
        left_lines: a.len(),
        right_lines: b.len(),
        common_prefix_lines: prefix,
        common_suffix_lines: suffix,
        left_changed_lines: a.len() - prefix - suffix,
        right_changed_lines: b.len() - prefix - suffix,
        left_possible_markers: marker_count(&a),
        right_possible_markers: marker_count(&b),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_summarizes_middle_without_mutating_or_double_counting() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let left = b"# Plan\nsame\nold\ntail\n";
        let right = b"# Plan\nsame\nnew\nextra\ntail\n";
        let a = lib.import(left).unwrap().0;
        let b = lib.import(right).unwrap().0;
        let c = lib.compare(a, b).unwrap();
        assert!(!c.exact_equal);
        assert_eq!(
            (
                c.left_lines,
                c.right_lines,
                c.common_prefix_lines,
                c.common_suffix_lines,
                c.left_changed_lines,
                c.right_changed_lines
            ),
            (4, 5, 2, 1, 1, 2)
        );
        assert_eq!(lib.get(a).unwrap().body.as_bytes(), left);
        assert_eq!(lib.get(b).unwrap().body.as_bytes(), right);
        assert!(lib.compare(a, a).is_err());
        lib.remove(b).unwrap();
        assert!(lib.compare(a, b).is_err());
    }
    #[test]
    fn comparison_preserves_newlines_and_labels_only_possible_markers() {
        let equal = compare_bodies("a\n", "a\n");
        assert!(equal.exact_equal);
        assert_eq!(
            (
                equal.common_prefix_lines,
                equal.common_suffix_lines,
                equal.left_changed_lines
            ),
            (1, 0, 0)
        );
        let ending = compare_bodies("a\n", "a");
        assert!(!ending.exact_equal);
        assert_eq!(
            (ending.left_changed_lines, ending.right_changed_lines),
            (1, 1)
        );
        let inserted = compare_bodies("a\nb\n", "a\nb\nc\n");
        assert_eq!(
            (inserted.left_changed_lines, inserted.right_changed_lines),
            (0, 1)
        );
        let markers = compare_bodies(
            "<<<<<<< HEAD\r\nold\r\n=======\r\nnew\r\n>>>>>>> branch\r\n",
            "# Plan\n",
        );
        assert_eq!(markers.left_possible_markers, 3);
        assert_eq!(markers.right_possible_markers, 0);
        assert!(!compare_bodies("日本語\r\n", "日本語\n").exact_equal);
        assert_eq!(
            compare_bodies("========\n", "# note").left_possible_markers,
            1
        );
        let huge = "a\n".repeat(32768);
        assert!(compare_bodies(&huge, &huge).exact_equal);
    }
    #[test]
    fn project_link_quota_rejects_overflow_without_mutating_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let note = lib.import(b"Keep private").unwrap().0;
        for n in 0..16 {
            lib.set_project_link(note, &format!("p{n:02}"), false, true)
                .unwrap();
        }
        let before = std::fs::read(root.path().join(SNAPSHOT)).unwrap();
        assert!(lib.set_project_link(note, "p16", false, true).is_err());
        assert_eq!(std::fs::read(root.path().join(SNAPSHOT)).unwrap(), before);
        assert_eq!(lib.get(note).unwrap().project_ids.len(), 16);
    }
    #[test]
    fn project_note_links_are_private_stable_and_stale_safe() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let a = lib.import(b"# First").unwrap().0;
        let b = lib.import(b"# Second").unwrap().0;
        lib.set_project_link(a, "project-a", false, true).unwrap();
        lib.set_project_link(a, "project-b", false, true).unwrap();
        lib.set_project_link(b, "project-b", false, true).unwrap();
        assert!(lib.set_project_link(a, "project-a", false, true).is_err());
        assert!(lib.set_project_link(a, "../escape", false, true).is_err());
        let lib = MemoryLibrary::new(root.path());
        assert_eq!(
            lib.get(a).unwrap().project_ids,
            vec!["project-a", "project-b"]
        );
        lib.set_project_link(a, "project-a", true, false).unwrap();
        assert_eq!(lib.get(a).unwrap().project_ids, vec!["project-b"]);
        assert_eq!(lib.get(b).unwrap().body, "# Second");
        assert!(!root.path().join("project-a").exists());
        lib.remove(a).unwrap();
        assert!(lib.set_project_link(a, "project-b", true, false).is_err());
    }
    #[test]
    fn legacy_library_reopens_and_imported_paths_remain_metadata_only() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(SNAPSHOT),
            r##"{"version":1,"next_id":2,"notes":[{"id":1,"body":"# Legacy"}]}"##,
        )
        .unwrap();
        let lib = MemoryLibrary::new(root.path());
        assert!(lib.get(1).unwrap().source_path.is_none());
        let id = lib
            .import_at_path(b"# Renamed heading", Some("Nested/Actual.md"))
            .unwrap()
            .0;
        assert_eq!(id, 2);
        assert!(!root.path().join("Nested").exists());
        let again = MemoryLibrary::new(root.path());
        assert_eq!(
            again.get(id).unwrap().source_path.as_deref(),
            Some("Nested/Actual.md")
        );
        let index = again
            .import(b"[[Actual]] [[Nested/Actual.md]] [[Nested/actual.md]]")
            .unwrap()
            .0;
        let r = again.links(index).unwrap();
        assert!(r.links[0].resolution == TitleResolution::Resolved(id));
        assert!(r.links[1].resolution == TitleResolution::Resolved(id));
        assert!(r.links[2].resolution == TitleResolution::Missing);
    }
    #[test]
    fn path_labelled_copies_distinguish_identity_and_resolve_qualified_links() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let a = lib
            .import_at_path(b"# Shared\nSame body", Some("Folder/Shared.md"))
            .unwrap()
            .0;
        let b = lib
            .import_at_path(b"# Shared\nSame body", Some("Other/Shared.md"))
            .unwrap()
            .0;
        assert_ne!(a, b);
        assert_eq!(
            lib.import_at_path(b"# Shared\nSame body", Some("Folder/Shared.md"))
                .unwrap(),
            (a, false)
        );
        let index = lib
            .import(b"# Index\n[[Folder/Shared]] [[Other/Shared.md]] [[Shared]]")
            .unwrap()
            .0;
        let report = lib.links(index).unwrap();
        assert!(report.links[0].resolution == TitleResolution::Resolved(a));
        assert!(report.links[1].resolution == TitleResolution::Resolved(b));
        assert!(report.links[2].resolution == TitleResolution::Ambiguous(vec![a, b]));
        assert_eq!(lib.backlinks(a).unwrap()[0].id, index);
        assert_eq!(lib.search("Folder/Shared").unwrap()[0].id, a);
        let newer = lib
            .import_at_path(b"# Shared\nChanged", Some("Folder/Shared.md"))
            .unwrap()
            .0;
        assert!(
            lib.links(index).unwrap().links[0].resolution
                == TitleResolution::Ambiguous(vec![a, newer])
        );
        assert!(lib.backlinks(a).unwrap().is_empty());
        assert_eq!(
            lib.get(b).unwrap().source_path.as_deref(),
            Some("Other/Shared.md")
        );
        for path in [
            "../Shared.md",
            "/Shared.md",
            "Folder/../Shared.md",
            "https://example.com/a.md",
            "Folder\\Shared.md",
            "Folder/.git/a.md",
            "Folder/file.txt",
            "Folder//Shared.md",
        ] {
            assert!(lib.import_at_path(b"Bad", Some(path)).is_err(), "{path}");
        }
    }
    #[test]
    fn title_links_exact_aliases_ambiguity_and_removal() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let a=lib.import(b"# A\n[[Guide|label]] [[Guide#Part]] [[Missing]] [[Twin]] [[guide]] [[#local]] ![[Guide]] [[Folder/Guide]] [[https://evil.test]]\n```\n[[Code]]\n```").unwrap().0;
        let g = lib.import(b"# Guide\nRead [[A]]").unwrap().0;
        let x = lib.import(b"# Twin\nOne").unwrap().0;
        let y = lib.import(b"# Twin\nTwo").unwrap().0;
        let report = lib.links(a).unwrap();
        assert!(!report.truncated);
        assert_eq!(report.links.len(), 5);
        assert!(report.links[4].resolution == TitleResolution::Missing);
        assert!(report.links[0].resolution == TitleResolution::Resolved(g));
        assert!(report.links[1].resolution == TitleResolution::Missing);
        assert!(report.links[2].resolution == TitleResolution::Ambiguous(vec![x, y]));
        assert!(report.links[3].resolution == TitleResolution::Missing);
        assert_eq!(lib.backlinks(g).unwrap()[0].id, a);
        assert_eq!(lib.backlinks(a).unwrap()[0].id, g);
        lib.remove(x).unwrap();
        assert!(lib.links(a).unwrap().links[2].resolution == TitleResolution::Resolved(y));
        lib.remove(g).unwrap();
        assert!(lib.links(a).unwrap().links[0].resolution == TitleResolution::Missing);
    }
    #[test]
    fn title_link_cap_is_explicit() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let body = (0..65)
            .map(|i| format!("[[Note {i}]]"))
            .collect::<Vec<_>>()
            .join(" ");
        let id = lib.import(body.as_bytes()).unwrap().0;
        let report = lib.links(id).unwrap();
        assert!(report.truncated);
        assert_eq!(report.links.len(), 64);
    }
    #[test]
    fn selected_copies_persist_search_and_remove_without_reusing_ids() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let bytes = "# Café\nPrivate text".as_bytes();
        let (a, true) = lib.import(bytes).unwrap() else {
            panic!()
        };
        assert_eq!(lib.import(bytes).unwrap(), (a, false));
        let lib = MemoryLibrary::new(root.path());
        assert_eq!(lib.search("CAFÉ").unwrap()[0].title, "Café");
        assert_eq!(lib.get(a).unwrap().body.as_bytes(), bytes);
        lib.remove(a).unwrap();
        assert!(lib.get(a).is_err());
        assert!(lib.import(b"Revised").unwrap().0 > a);
    }
    #[test]
    fn quotas_and_invalid_imports_preserve_existing_copies() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        assert!(lib.import(&[0xff]).is_err());
        assert!(lib.import(b"\0").is_err());
        assert!(lib.import(b" ").is_err());
        assert!(lib.import(&vec![b'a'; MAX_NOTE_BYTES + 1]).is_err());
        for i in 0..MAX_NOTES {
            let mut bytes = vec![b'a'; MAX_NOTE_BYTES];
            bytes[0] = b'A' + i as u8;
            lib.import(&bytes).unwrap();
        }
        assert!(lib.import(b"x").is_err());
        assert_eq!(lib.list().unwrap().len(), MAX_NOTES);
        lib.remove(1).unwrap();
        assert!(lib.import(b"x").is_ok());
    }
    #[test]
    fn concurrent_admission_never_exceeds_quota() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        for i in 0..MAX_NOTES - 1 {
            lib.import(format!("note {i}").as_bytes()).unwrap();
        }
        let barrier = std::sync::Barrier::new(2);
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                barrier.wait();
                lib.import(b"writer one").is_ok()
            });
            let b = scope.spawn(|| {
                barrier.wait();
                lib.import(b"writer two").is_ok()
            });
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(a, b);
        assert_eq!(lib.list().unwrap().len(), MAX_NOTES);
    }
    #[test]
    fn corrupt_snapshot_fails_closed() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        fs::write(root.path().join(SNAPSHOT), b"{}").unwrap();
        assert!(lib.list().is_err());
        assert!(lib.import(b"x").is_err());
        assert_eq!(fs::read(root.path().join(SNAPSHOT)).unwrap(), b"{}");
    }
    #[cfg(unix)]
    #[test]
    fn symlink_and_hardlink_snapshots_rejected() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let external = other.path().join("note");
        fs::write(&external, b"{}").unwrap();
        symlink(&external, root.path().join(SNAPSHOT)).unwrap();
        let lib = MemoryLibrary::new(root.path());
        assert!(lib.import(b"x").is_err());
        fs::remove_file(root.path().join(SNAPSHOT)).unwrap();
        fs::hard_link(&external, root.path().join(SNAPSHOT)).unwrap();
        assert!(lib.import(b"x").is_err());
        assert_eq!(fs::read(&external).unwrap(), b"{}");
    }
}
