//! Explicit private historical Markdown checkout subset. Not a Git worktree.
//!
//! Only selected eligible path/blob pairs can be copied. No .git, config,
//! hooks, history, executable permissions, remote freshness, source writes,
//! or overwrite behavior. The caller must select an existing trusted
//! app-private destination parent and approve the exact plan before copying.

use crate::{
    git_note_review::GitNoteOrigin,
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_remote::is_credential_shaped_git_label,
    memory_library::{MAX_NOTE_BYTES, validate_source_path},
};
use serde::Serialize;
use std::{io, path::Path};

pub const MAX_CHECKOUT_NOTES: usize = 16;
pub const MAX_CHECKOUT_BYTES: usize = 1024 * 1024;
const MAX_CHECKOUT_DEPTH: usize = 16;
const MANIFEST_NAME: &str = ".agent-rescue-checkout.json";

#[derive(Clone, Copy)]
pub struct CheckoutSelection<'a> {
    pub path: &'a str,
    pub blob_id: &'a str,
}

#[derive(Serialize)]
pub struct CheckoutManifestEntry {
    path: String,
    blob_id: String,
    byte_count: usize,
}
impl CheckoutManifestEntry {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn blob_id(&self) -> &str {
        &self.blob_id
    }
    pub fn byte_count(&self) -> usize {
        self.byte_count
    }
}

/// Deterministic metadata only. No note bodies or absolute paths.
#[derive(Serialize)]
pub struct CheckoutManifest {
    version: u32,
    partial_historical_markdown_subset: bool,
    origin: GitNoteOrigin,
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    root_tree_id: String,
    destination_id: String,
    entries: Vec<CheckoutManifestEntry>,
}
impl CheckoutManifest {
    pub fn entries(&self) -> &[CheckoutManifestEntry] {
        &self.entries
    }
    pub fn origin(&self) -> GitNoteOrigin {
        self.origin
    }
    pub fn commit_id(&self) -> &str {
        &self.commit_id
    }
    pub fn root_tree_id(&self) -> &str {
        &self.root_tree_id
    }
    pub fn destination_id(&self) -> &str {
        &self.destination_id
    }
}

pub struct PrivateCheckoutPlan {
    manifest: CheckoutManifest,
    bodies: Vec<Vec<u8>>,
    digest: String,
}
/// A consumed review, still not permission to choose an arbitrary parent
/// directory. The platform must separately authorize the app-private root.
pub struct ApprovedPrivateCheckout(PrivateCheckoutPlan);
pub struct MaterializedPrivateCheckout {
    manifest: CheckoutManifest,
    durability_confirmed: bool,
}
impl MaterializedPrivateCheckout {
    pub fn manifest(&self) -> &CheckoutManifest {
        &self.manifest
    }
    /// Rename was successful. False means final parent fsync failed, not
    /// that the published directory was rolled back or safe to retry.
    pub fn durability_confirmed(&self) -> bool {
        self.durability_confirmed
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn manifest_bytes(m: &CheckoutManifest) -> io::Result<Vec<u8>> {
    serde_json::to_vec(m).map_err(|_| invalid("checkout manifest encoding failed"))
}

/// Build a sorted, immutable partial extraction plan; no filesystem access,
/// network or inferred selections. The destination leaf ID is review-bound.
pub fn prepare_private_checkout(
    snapshot: &VerifiedPublicGitSnapshot,
    reviewed_commit: &str,
    destination_id: &str,
    selections: &[CheckoutSelection<'_>],
) -> io::Result<PrivateCheckoutPlan> {
    if snapshot.source().commit_id() != reviewed_commit
        || snapshot.snapshot().commit_id() != reviewed_commit
        || selections.is_empty()
        || selections.len() > MAX_CHECKOUT_NOTES
        || destination_id.is_empty()
        || destination_id.len() > 64
        || !destination_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(invalid(
            "invalid reviewed checkout identity or selection quota",
        ));
    }
    let source = snapshot.source();
    if [source.owner(), source.repo(), source.branch()]
        .into_iter()
        .any(is_credential_shaped_git_label)
    {
        return Err(invalid("credential-like checkout source label"));
    }
    let mut sorted = selections.to_vec();
    sorted.sort_unstable_by(|a, b| a.path.cmp(b.path));
    let mut folded = std::collections::HashSet::new();
    let mut total = 0usize;
    let mut entries = Vec::with_capacity(sorted.len());
    let mut bodies = Vec::with_capacity(sorted.len());
    for selection in sorted {
        validate_source_path(selection.path)
            .map_err(|_| invalid("invalid selected checkout path"))?;
        if selection.path.split('/').count() > MAX_CHECKOUT_DEPTH
            || !folded.insert(selection.path.to_lowercase())
        {
            return Err(invalid("duplicate or excessive-depth checkout path"));
        }
        let bytes = snapshot.selected_note_bytes(selection.path, selection.blob_id)?;
        if bytes.is_empty() || bytes.len() > MAX_NOTE_BYTES || std::str::from_utf8(bytes).is_err() {
            return Err(invalid("invalid selected checkout note bytes"));
        }
        total = total
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_CHECKOUT_BYTES)
            .ok_or_else(|| invalid("checkout note bytes exceed limit"))?;
        entries.push(CheckoutManifestEntry {
            path: selection.path.to_owned(),
            blob_id: selection.blob_id.to_owned(),
            byte_count: bytes.len(),
        });
        bodies.push(bytes.to_vec());
    }
    let manifest = CheckoutManifest {
        version: 1,
        partial_historical_markdown_subset: true,
        origin: source.origin(),
        owner: source.owner().into(),
        repo: source.repo().into(),
        branch: source.branch().into(),
        commit_id: reviewed_commit.into(),
        root_tree_id: snapshot.snapshot().root_tree_id().into(),
        destination_id: destination_id.into(),
        entries,
    };
    let mut h = blake3::Hasher::new();
    h.update(b"agent-rescue/private-checkout-plan/v1\0");
    let metadata = manifest_bytes(&manifest)?;
    for field in std::iter::once(metadata.as_slice()).chain(bodies.iter().map(Vec::as_slice)) {
        h.update(&(field.len() as u64).to_le_bytes());
        h.update(field);
    }
    Ok(PrivateCheckoutPlan {
        manifest,
        bodies,
        digest: h.finalize().to_hex().to_string(),
    })
}

impl PrivateCheckoutPlan {
    pub fn manifest(&self) -> &CheckoutManifest {
        &self.manifest
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// Explicit consuming review check. A digest identifies exact planned
    /// bytes and metadata, not user assent or destination permission itself.
    pub fn confirm(self, reviewed_digest: &str) -> io::Result<ApprovedPrivateCheckout> {
        if self.digest != reviewed_digest {
            return Err(invalid("private checkout review digest mismatch"));
        }
        Ok(ApprovedPrivateCheckout(self))
    }
}
impl ApprovedPrivateCheckout {
    /// Publish one isolated private directory under an independently approved
    /// existing private parent. No overwrite or fallback on unsupported OS.
    pub fn materialize(self, private_parent: &Path) -> io::Result<MaterializedPrivateCheckout> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            materialize::publish(self.0, private_parent)
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let _ = (self, private_parent);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "atomic private checkout publication unsupported",
            ))
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod materialize {
    use super::*;
    use std::{
        collections::BTreeSet,
        ffi::CString,
        fs::{self, File, Metadata, OpenOptions},
        io::Write,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        },
        path::{Component, PathBuf},
    };

    fn same(a: &Metadata, b: &Metadata) -> bool {
        a.dev() == b.dev() && a.ino() == b.ino()
    }

    fn private_directory(meta: &Metadata) -> bool {
        meta.is_dir() && meta.mode() & 0o077 == 0 && meta.uid() == unsafe { libc::geteuid() }
    }

    fn open_parent(path: &Path) -> io::Result<(PathBuf, File)> {
        if path.components().any(|c| c == Component::ParentDir) {
            return Err(invalid(
                "private checkout parent must not use parent traversal",
            ));
        }
        // Strip redundant trailing slashes/dot components before lstat
        // so a symlink written with a trailing slash cannot evade the check.
        let normalized: PathBuf = path.components().collect();
        let selected = fs::symlink_metadata(&normalized)?;
        if !private_directory(&selected) {
            return Err(invalid(
                "checkout parent must be an existing private real directory",
            ));
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&normalized)?;
        if !same(&selected, &file.metadata()?) {
            return Err(invalid("private checkout parent changed"));
        }
        let canonical = fs::canonicalize(&normalized)?;
        if !same(&selected, &fs::symlink_metadata(&canonical)?) {
            return Err(invalid("private checkout parent alias changed"));
        }
        Ok((canonical, file))
    }
    fn component(name: &str) -> io::Result<CString> {
        if name.is_empty() || matches!(name, "." | "..") || name.contains('/') {
            return Err(invalid("invalid checkout component"));
        }
        CString::new(name).map_err(|_| invalid("invalid checkout component bytes"))
    }
    fn open_dir(dir: &File, name: &str) -> io::Result<File> {
        let name = component(name)?;
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        if !private_directory(&file.metadata()?) {
            return Err(invalid("unsafe checkout staging directory"));
        }
        Ok(file)
    }
    fn mkdir(dir: &File, name: &str) -> io::Result<()> {
        let name = component(name)?;
        let rc = unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o700) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn write_file(dir: &File, name: &str, bytes: &[u8]) -> io::Result<()> {
        let name = component(name)?;
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut file = unsafe { File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o077 != 0 {
            return Err(invalid("unsafe checkout staging file"));
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    }

    /// All writes happen under a freshly created, exclusively owned staging
    /// directory in the user-authorized app-private parent. A TempDir guard
    /// removes unpublished contents on error. Existing destination leaves are
    /// never opened, removed or overwritten; kernel no-replace is mandatory.
    pub(super) fn publish(
        plan: PrivateCheckoutPlan,
        parent_path: &Path,
    ) -> io::Result<MaterializedPrivateCheckout> {
        let (canonical, parent) = open_parent(parent_path)?;
        let stage = tempfile::Builder::new()
            .prefix(".checkout-stage-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(&canonical)?;
        let stage_name = stage
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("invalid staging directory name"))?;
        let current_stage = open_dir(&parent, stage_name)?;
        if !same(
            &current_stage.metadata()?,
            &fs::symlink_metadata(stage.path())?,
        ) {
            return Err(invalid("private checkout staging identity changed"));
        }
        let mut created = BTreeSet::<String>::new();
        for (entry, body) in plan.manifest.entries.iter().zip(&plan.bodies) {
            let mut dir = current_stage.try_clone()?;
            let mut prefix = String::new();
            let mut parts = entry.path.split('/').peekable();
            while let Some(part) = parts.next() {
                if parts.peek().is_none() {
                    write_file(&dir, part, body)?;
                    dir.sync_all()?;
                    break;
                }
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                if created.insert(prefix.clone()) {
                    mkdir(&dir, part)?;
                    dir.sync_all()?;
                }
                dir = open_dir(&dir, part)?;
            }
        }
        write_file(
            &current_stage,
            MANIFEST_NAME,
            &manifest_bytes(&plan.manifest)?,
        )?;
        current_stage.sync_all()?;
        if !same(&parent.metadata()?, &fs::symlink_metadata(&canonical)?)
            || !same(
                &current_stage.metadata()?,
                &open_dir(&parent, stage_name)?.metadata()?,
            )
        {
            return Err(invalid("checkout parent or staging identity changed"));
        }
        let old = component(stage_name)?;
        let new = component(plan.manifest.destination_id())?;
        // Atomic same-directory publication, with no replacement possible.
        // Android kernels/filesystems that lack renameat2 return error: no fallback.
        let rc = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                parent.as_raw_fd(),
                old.as_ptr(),
                parent.as_raw_fd(),
                new.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        // Do not attempt any path-based deletion after successful publication.
        let _ = stage.keep();
        let durability_confirmed = parent.sync_all().is_ok();
        Ok(MaterializedPrivateCheckout {
            manifest: plan.manifest,
            durability_confirmed,
        })
    }
}
