//! Private, bounded history of successful local context preparation. Receipts
//! are metadata, not permission to reconstruct notes or evidence of delivery.
use crate::{
    RescueError, Result,
    database::DatabaseStore,
    memory_context::{ContextPreview, LocalContextPackage, MAX_CONTEXT_BYTES, MAX_CONTEXT_NOTES},
    memory_library::MemoryLibrary,
    open_regular, validate_id,
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// Retain the newest 128 distinct preparation receipts across all local tasks.
pub const MAX_CONTEXT_RECEIPTS: usize = 128;
const MAX_FILE_BYTES: usize = 128 * 1024;
const SNAPSHOT: &str = ".context-preparations.json";
const LOCK: &str = ".context-preparations.lock";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReceiptKind {
    LocalPreparationOnly,
}

/// Historical metadata only. The digest is sensitive local metadata, not an
/// authentication token; neither it nor this record should be exported.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextPreparationReceipt {
    sequence: u64,
    kind: ReceiptKind,
    project_id: String,
    project_revision: u64,
    task_id: String,
    recipient_id: String,
    note_ids: Vec<u64>,
    byte_count: usize,
    digest: String,
}

impl ContextPreparationReceipt {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn project_revision(&self) -> u64 {
        self.project_revision
    }
    pub fn task_id(&self) -> &str {
        &self.task_id
    }
    pub fn recipient_id(&self) -> &str {
        &self.recipient_id
    }
    pub fn note_ids(&self) -> &[u64] {
        &self.note_ids
    }
    pub fn byte_count(&self) -> usize {
        self.byte_count
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }

    fn validate(&self) -> Result<()> {
        for id in [&self.project_id, &self.task_id, &self.recipient_id] {
            validate_id(id)?;
        }
        if self.sequence == 0
            || self.project_revision == 0
            || self.note_ids.is_empty()
            || self.note_ids.len() > MAX_CONTEXT_NOTES
            || self.note_ids[0] == 0
            || self.note_ids.windows(2).any(|pair| pair[0] >= pair[1])
            || self.byte_count == 0
            || self.byte_count > MAX_CONTEXT_BYTES
            || self.digest.len() != 64
            || !self
                .digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(RescueError::Invalid("invalid context preparation receipt"));
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    next_sequence: u64,
    receipts: Vec<ContextPreparationReceipt>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            version: 1,
            next_sequence: 1,
            receipts: vec![],
        }
    }
}

impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.version != 1
            || self.next_sequence == 0
            || self.receipts.len() > MAX_CONTEXT_RECEIPTS
            || self.receipts.is_empty() && self.next_sequence != 1
            || self
                .receipts
                .last()
                .is_some_and(|r| r.sequence.checked_add(1) != Some(self.next_sequence))
            || self
                .receipts
                .windows(2)
                .any(|pair| pair[0].sequence.checked_add(1) != Some(pair[1].sequence))
        {
            return Err(RescueError::Invalid(
                "context preparation history schema or retention",
            ));
        }
        let mut digests = HashSet::new();
        for receipt in &self.receipts {
            receipt.validate()?;
            if !digests.insert(&receipt.digest) {
                return Err(RescueError::Invalid("duplicate context preparation digest"));
            }
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    checksum: String,
    snapshot: Snapshot,
}

/// The Markdown library and receipt history share this existing app-private
/// directory. The legacy method uses a co-located database; split-state callers
/// must supply a database bound to the explicit preview. Never use a shared or
/// Git-synced directory.
pub struct ContextReceiptStore {
    root: PathBuf,
}

impl ContextReceiptStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }

    fn checked_root(&self) -> Result<PathBuf> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(RescueError::Invalid(
                "context receipt root must be a directory",
            ));
        }
        Ok(fs::canonicalize(&self.root)?)
    }

    fn lock(root: &Path) -> Result<File> {
        let f = open_regular(
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
            &root.join(LOCK),
        )?;
        check_links(&f)?;
        FileExt::lock_exclusive(&f)?;
        Ok(f)
    }

    fn load(root: &Path) -> Result<Snapshot> {
        let f = match open_regular(OpenOptions::new().read(true), &root.join(SNAPSHOT)) {
            Ok(f) => f,
            Err(RescueError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Snapshot::default());
            }
            Err(e) => return Err(e),
        };
        check_links(&f)?;
        let mut bytes = vec![];
        f.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err(RescueError::Invalid(
                "context preparation history exceeds file quota",
            ));
        }
        let envelope: Envelope = serde_json::from_slice(&bytes)?;
        envelope.snapshot.validate()?;
        if blake3::hash(&serde_json::to_vec(&envelope.snapshot)?)
            .to_hex()
            .as_str()
            != envelope.checksum
        {
            return Err(RescueError::Integrity);
        }
        Ok(envelope.snapshot)
    }

    fn save(root: &Path, snapshot: Snapshot) -> Result<()> {
        snapshot.validate()?;
        let checksum = blake3::hash(&serde_json::to_vec(&snapshot)?)
            .to_hex()
            .to_string();
        let bytes = serde_json::to_vec(&Envelope { checksum, snapshot })?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err(RescueError::Invalid(
                "context preparation history exceeds file quota",
            ));
        }
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(root.join(SNAPSHOT)).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(root)?.sync_all()?;
        Ok(())
    }

    /// Explicitly confirm and record the local artifact. Re-check the live
    /// persisted project both before and after reading the private library;
    /// the note selection itself is validated against one locked snapshot.
    /// The receipt records a point-in-time preparation, never a grant or a
    /// guarantee that either source remains unchanged after the operation.
    /// A repeat of an identical currently valid review returns its original
    /// retained receipt (not another event).
    pub fn confirm_and_record(
        &self,
        preview: &ContextPreview,
        approved_digest: &str,
    ) -> Result<(LocalContextPackage, ContextPreparationReceipt)> {
        let root = self.checked_root()?;
        let database = DatabaseStore::new(&root);
        self.confirm_and_record_inner(preview, approved_digest, &database, false)
    }

    /// Android keeps its authoritative project database under a separate
    /// app-private state directory. The caller must supply the very same
    /// DatabaseStore used to prepare the preview, not an arbitrary user path.
    pub fn confirm_and_record_with_database(
        &self,
        preview: &ContextPreview,
        approved_digest: &str,
        database: &DatabaseStore,
    ) -> Result<(LocalContextPackage, ContextPreparationReceipt)> {
        self.confirm_and_record_inner(preview, approved_digest, database, true)
    }

    fn confirm_and_record_inner(
        &self,
        preview: &ContextPreview,
        approved_digest: &str,
        database: &DatabaseStore,
        require_database_binding: bool,
    ) -> Result<(LocalContextPackage, ContextPreparationReceipt)> {
        if preview.digest() != approved_digest {
            return Err(RescueError::Invalid(
                "context review does not match selection",
            ));
        }
        let root = self.checked_root()?;
        let _lock = Self::lock(&root)?;
        let mut snapshot = Self::load(&root)?;
        let (project_id, task_id, recipient_id, note_ids) = preview.receipt_scope();
        preview.validate_database(database, require_database_binding)?;
        let project = database.load(project_id)?;
        let package = preview.confirm(&project, &MemoryLibrary::new(&root), approved_digest)?;
        preview.validate_database(database, require_database_binding)?;
        if database.load(project_id)? != project {
            return Err(RescueError::Invalid(
                "project changed during context preparation",
            ));
        }
        let receipt = ContextPreparationReceipt {
            sequence: snapshot.next_sequence,
            kind: ReceiptKind::LocalPreparationOnly,
            project_id: project_id.to_owned(),
            project_revision: project.revision(),
            task_id: task_id.to_owned(),
            recipient_id: recipient_id.to_owned(),
            note_ids: note_ids.to_vec(),
            byte_count: package.as_str().len(),
            digest: approved_digest.to_owned(),
        };
        receipt.validate()?;
        if let Some(existing) = snapshot
            .receipts
            .iter()
            .find(|r| r.digest == receipt.digest)
        {
            let mut expected = receipt.clone();
            expected.sequence = existing.sequence;
            if *existing != expected {
                return Err(RescueError::Integrity);
            }
            return Ok((package, existing.clone()));
        }
        snapshot.next_sequence = snapshot
            .next_sequence
            .checked_add(1)
            .ok_or(RescueError::Invalid("context receipt sequence exhausted"))?;
        if snapshot.receipts.len() == MAX_CONTEXT_RECEIPTS {
            snapshot.receipts.remove(0);
        }
        snapshot.receipts.push(receipt.clone());
        Self::save(&root, snapshot)?;
        Ok((package, receipt))
    }

    /// Historical private metadata only, newest first. Revoked note links or
    /// reassignment do not erase history and cannot restore old note contents.
    pub fn list_for_task(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Vec<ContextPreparationReceipt>> {
        validate_id(project_id)?;
        validate_id(task_id)?;
        let root = self.checked_root()?;
        let _lock = Self::lock(&root)?;
        Ok(Self::load(&root)?
            .receipts
            .into_iter()
            .rev()
            .filter(|r| r.project_id == project_id && r.task_id == task_id)
            .collect())
    }
}

fn check_links(file: &File) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata()?.nlink() != 1 {
            return Err(RescueError::Invalid(
                "context receipt hard links not allowed",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}
