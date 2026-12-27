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
    /// Historical labels, not authenticated account or live ref evidence.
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
/// Count-only success observation of the complete selected subset. No
/// private paths, body bytes or stored manifest content are exposed.
#[derive(Debug, PartialEq, Eq)]
pub struct CheckoutReadback {
    verified_notes: usize,
    verified_bytes: usize,
    verified_directories: usize,
}
impl CheckoutReadback {
    pub fn verified_notes(&self) -> usize {
        self.verified_notes
    }
    pub fn verified_bytes(&self) -> usize {
        self.verified_bytes
    }
    /// Includes the published subset root and each selected nested directory.
    pub fn verified_directories(&self) -> usize {
        self.verified_directories
    }
}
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

/// A point-in-time readback result after successful atomic publication.
/// Failure does not mean rollback or permission to retry.
#[derive(Debug, PartialEq, Eq)]
pub enum CheckoutPublicationReadback {
    Verified(CheckoutReadback),
    Unverified,
}

/// Publication succeeded. Durability and exact readback are independent.
pub struct VerifiedMaterializedPrivateCheckout {
    published: MaterializedPrivateCheckout,
    readback: CheckoutPublicationReadback,
    review_digest: String,
}
impl VerifiedMaterializedPrivateCheckout {
    pub fn manifest(&self) -> &CheckoutManifest {
        self.published.manifest()
    }
    pub fn durability_confirmed(&self) -> bool {
        self.published.durability_confirmed()
    }
    pub fn readback(&self) -> &CheckoutPublicationReadback {
        &self.readback
    }
    pub fn review_digest(&self) -> &str {
        &self.review_digest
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
        || is_credential_shaped_git_label(destination_id)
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
    /// Borrow the exact immutable UTF-8 bytes selected in the same sorted
    /// order as `manifest().entries()`. This is private untrusted content:
    /// native review callers must display it inertly with protective page
    /// handling, never interpret it as markup, commands or external links.
    /// No fetch, filesystem read, mutation or approval occurs.
    pub fn review_note_body(&self, index: usize) -> Option<&str> {
        std::str::from_utf8(self.bodies.get(index)?).ok()
    }
    /// Compare a published subset against the retained reviewed plan without
    /// creating a lock, writing, following aliases, or reading unplanned files.
    /// Success is a point-in-time observation, not a durable receipt or proof
    /// of who wrote the directory. Concurrent changes may invalidate it.
    pub fn verify_published(
        &self,
        private_parent: &Path,
        reviewed_digest: &str,
    ) -> io::Result<CheckoutReadback> {
        if self.digest != reviewed_digest {
            return Err(invalid("private checkout review digest mismatch"));
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            materialize::verify(self, private_parent)
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let _ = private_parent;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "private checkout readback unsupported",
            ))
        }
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
                .map(materialize::Published::into_materialized)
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
    /// Publish once, then read back against the exact retained reviewed plan
    /// and the same directory identity. Err means publication was not
    /// observed; after successful rename, any verification failure is
    /// returned as a published but Unverified result. No repair or retry.
    pub fn materialize_and_verify(
        self,
        private_parent: &Path,
    ) -> io::Result<VerifiedMaterializedPrivateCheckout> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            materialize::publish(self.0, private_parent)
                .map(|published| published.into_verified(private_parent))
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
    /// Native publication uses only the retained app-private root descriptor.
    /// Once renamed, readback failure remains Published/Unverified.
    pub fn materialize_in_private_root(
        self,
        root: &crate::checkout_private_root::PrivateCheckoutRoot,
    ) -> io::Result<VerifiedMaterializedPrivateCheckout> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            materialize::publish_private(self.0, root)
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let _ = (self, root);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "private checkout publication unsupported",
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
        io::{Read, Write},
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

    /// Bounded in-memory trie of the exact expected file/directory namespace.
    /// Manifest bytes are reconstructed from the retained plan, never parsed
    /// out of the disk copy or treated as independent authority.
    #[derive(Default)]
    struct ExpectedDirectory<'a> {
        children: std::collections::BTreeMap<&'a str, ExpectedEntry<'a>>,
    }
    enum ExpectedEntry<'a> {
        Directory(ExpectedDirectory<'a>),
        File(&'a [u8]),
    }
    impl<'a> ExpectedDirectory<'a> {
        fn insert(&mut self, path: &'a str, bytes: &'a [u8]) -> io::Result<()> {
            if let Some((head, tail)) = path.split_once('/') {
                match self
                    .children
                    .entry(head)
                    .or_insert_with(|| ExpectedEntry::Directory(ExpectedDirectory::default()))
                {
                    ExpectedEntry::Directory(dir) => dir.insert(tail, bytes),
                    ExpectedEntry::File(_) => Err(invalid("invalid expected checkout namespace")),
                }
            } else if self
                .children
                .insert(path, ExpectedEntry::File(bytes))
                .is_some()
            {
                Err(invalid("duplicate expected checkout entry"))
            } else {
                Ok(())
            }
        }
    }

    fn metadata_stable(a: &Metadata, b: &Metadata) -> bool {
        same(a, b)
            && a.len() == b.len()
            && a.mode() == b.mode()
            && a.nlink() == b.nlink()
            && a.uid() == b.uid()
            && a.mtime() == b.mtime()
            && a.mtime_nsec() == b.mtime_nsec()
            && a.ctime() == b.ctime()
            && a.ctime_nsec() == b.ctime_nsec()
    }

    /// Own a DIR stream and close its duplicated descriptor on every path.
    struct DirStream(*mut libc::DIR);
    impl Drop for DirStream {
        fn drop(&mut self) {
            unsafe { libc::closedir(self.0) };
        }
    }

    #[cfg(target_os = "linux")]
    unsafe fn errno_pointer() -> *mut libc::c_int {
        unsafe { libc::__errno_location() }
    }
    #[cfg(target_os = "android")]
    unsafe fn errno_pointer() -> *mut libc::c_int {
        unsafe { libc::__errno() }
    }

    /// Use a new directory stream rooted at the same descriptor, not a path
    /// traversal through /proc or the caller's potentially changed path.
    /// Only planned names are retained, and enumeration stops at the first
    /// unexpected entry. A null read with errno is not treated as EOF.
    fn verify_names(dir: &File, expected: &ExpectedDirectory<'_>) -> io::Result<()> {
        let dot = c".";
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                dot.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let raw = unsafe { libc::fdopendir(fd) };
        if raw.is_null() {
            let err = io::Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(err);
        }
        let stream = DirStream(raw);
        let mut seen = BTreeSet::new();
        loop {
            let errno = unsafe { errno_pointer() };
            unsafe { *errno = 0 };
            let entry = unsafe { libc::readdir(stream.0) };
            if entry.is_null() {
                if unsafe { *errno } != 0 {
                    return Err(io::Error::last_os_error());
                }
                break;
            }
            let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) }
                .to_str()
                .map_err(|_| invalid("unexpected checkout entry"))?;
            if matches!(name, "." | "..") {
                continue;
            }
            let Some((known, _)) = expected.children.get_key_value(name) else {
                return Err(invalid("unexpected checkout entry"));
            };
            if !seen.insert(*known) {
                return Err(invalid("duplicate checkout entry during readback"));
            }
        }
        if seen.len() != expected.children.len() {
            return Err(invalid("missing checkout entry"));
        }
        Ok(())
    }

    fn open_private_read_file(dir: &File, name: &str) -> io::Result<File> {
        let name = component(name)?;
        // Preflight a non-following stat to avoid opening known devices or
        // FIFOs; O_NONBLOCK prevents a raced FIFO from blocking open.
        let mut raw = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                name.as_ptr(),
                raw.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        let selected = unsafe { raw.assume_init() };
        if selected.st_mode & libc::S_IFMT != libc::S_IFREG || selected.st_nlink != 1 {
            return Err(invalid("unsupported checkout file type"));
        }
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        #[allow(clippy::unnecessary_cast)]
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.mode() & 0o177 != 0
            || meta.uid() != unsafe { libc::geteuid() }
            || selected.st_dev as u64 != meta.dev()
            || selected.st_ino as u64 != meta.ino()
        {
            return Err(invalid("unsafe or changed checkout file"));
        }
        Ok(file)
    }

    fn verify_file(dir: &File, name: &str, expected: &[u8]) -> io::Result<Metadata> {
        let file = open_private_read_file(dir, name)?;
        let before = file.metadata()?;
        if before.len() != expected.len() as u64 {
            return Err(invalid("checkout file differs from reviewed bytes"));
        }
        let mut bytes = Vec::new();
        (&file)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        let after = file.metadata()?;
        if bytes != expected
            || !metadata_stable(&before, &after)
            || !metadata_stable(&after, &open_private_read_file(dir, name)?.metadata()?)
        {
            return Err(invalid("checkout file differs or changed during readback"));
        }
        Ok(after)
    }

    struct ObservedEntry {
        path: String,
        is_dir: bool,
        metadata: Metadata,
    }

    fn verify_directory(
        dir: &File,
        expected: &ExpectedDirectory<'_>,
        prefix: &str,
        all_observed: &mut Vec<ObservedEntry>,
    ) -> io::Result<(usize, Metadata)> {
        let before = dir.metadata()?;
        verify_names(dir, expected)?;
        let mut directories = 1;
        let mut observations = Vec::with_capacity(expected.children.len());
        for (&name, child) in &expected.children {
            let path = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            match child {
                ExpectedEntry::Directory(sub) => {
                    let (count, meta) =
                        verify_directory(&open_dir(dir, name)?, sub, &path, all_observed)?;
                    directories += count;
                    observations.push((name, true, meta));
                }
                ExpectedEntry::File(bytes) => {
                    let meta = verify_file(dir, name, bytes)?;
                    all_observed.push(ObservedEntry {
                        path,
                        is_dir: false,
                        metadata: meta.clone(),
                    });
                    observations.push((name, false, meta));
                }
            }
        }
        // Reopen every child and check metadata after sibling observation.
        verify_names(dir, expected)?;
        for (name, is_dir, old) in observations {
            let current = if is_dir {
                open_dir(dir, name)?
            } else {
                open_private_read_file(dir, name)?
            };
            if !metadata_stable(&old, &current.metadata()?) {
                return Err(invalid("checkout entry changed during readback"));
            }
        }
        let after = dir.metadata()?;
        if !metadata_stable(&before, &after) {
            return Err(invalid("checkout directory changed during readback"));
        }
        all_observed.push(ObservedEntry {
            path: prefix.to_owned(),
            is_dir: true,
            metadata: after.clone(),
        });
        Ok((directories, after))
    }

    /// Revisit the complete observed tree, not only directory metadata at the
    /// root. An in-place edit of a nested file need not touch any ancestor
    /// directory timestamps. No paths or unexpected contents are exposed.
    /// These bounded rechecks narrow ordinary race windows; separate reads
    /// still cannot establish a transactional, permanent filesystem snapshot.
    fn recheck_observations(
        root: &File,
        expected: &ExpectedDirectory<'_>,
        observations: &[ObservedEntry],
    ) -> io::Result<()> {
        for observation in observations {
            let mut dir = root.try_clone()?;
            let mut expected_dir = expected;
            if observation.path.is_empty() {
                verify_names(&dir, expected_dir)?;
            } else {
                let mut parts = observation.path.split('/').peekable();
                while let Some(part) = parts.next() {
                    match expected_dir.children.get(part) {
                        Some(ExpectedEntry::Directory(next)) => {
                            dir = open_dir(&dir, part)?;
                            expected_dir = next;
                            if parts.peek().is_none() {
                                if !observation.is_dir {
                                    return Err(invalid("invalid checkout readback observation"));
                                }
                                verify_names(&dir, expected_dir)?;
                            }
                        }
                        Some(ExpectedEntry::File(_))
                            if parts.peek().is_none() && !observation.is_dir =>
                        {
                            dir = open_private_read_file(&dir, part)?;
                        }
                        _ => return Err(invalid("invalid checkout readback observation")),
                    }
                }
            }
            if !metadata_stable(&observation.metadata, &dir.metadata()?) {
                return Err(invalid("checkout descendant changed during readback"));
            }
        }
        Ok(())
    }

    pub(super) fn verify(
        plan: &PrivateCheckoutPlan,
        parent_path: &Path,
    ) -> io::Result<CheckoutReadback> {
        let (canonical, parent) = open_parent(parent_path)?;
        let root = open_dir(&parent, plan.manifest.destination_id())?;
        verify_anchored(plan, parent_path, &canonical, &parent, &root)
    }

    fn verify_anchored(
        plan: &PrivateCheckoutPlan,
        parent_path: &Path,
        canonical: &Path,
        parent: &File,
        root: &File,
    ) -> io::Result<CheckoutReadback> {
        verify_anchored_checked(plan, parent, root, || {
            if !same(&parent.metadata()?, &fs::symlink_metadata(canonical)?)
                || !same(
                    &parent.metadata()?,
                    &open_parent(parent_path)?.1.metadata()?,
                )
            {
                return Err(invalid("checkout parent identity changed during readback"));
            }
            Ok(())
        })
    }

    fn verify_anchored_checked(
        plan: &PrivateCheckoutPlan,
        parent: &File,
        root: &File,
        recheck: impl Fn() -> io::Result<()>,
    ) -> io::Result<CheckoutReadback> {
        recheck()?;
        // Never accept a replacement directory (even identical bytes) as
        // evidence of the just-published inode.
        if !same(
            &root.metadata()?,
            &open_dir(parent, plan.manifest.destination_id())?.metadata()?,
        ) {
            return Err(invalid("checkout identity changed before readback"));
        }
        let manifest = manifest_bytes(&plan.manifest)?;
        let mut expected = ExpectedDirectory::default();
        expected.insert(MANIFEST_NAME, &manifest)?;
        for (entry, bytes) in plan.manifest.entries.iter().zip(&plan.bodies) {
            expected.insert(entry.path(), bytes)?;
        }
        let mut all_observed = Vec::new();
        let (verified_directories, observed) =
            verify_directory(root, &expected, "", &mut all_observed)?;
        recheck_observations(root, &expected, &all_observed)?;
        recheck()?;
        if !metadata_stable(
            &observed,
            &open_dir(parent, plan.manifest.destination_id())?.metadata()?,
        ) {
            return Err(invalid("checkout identity changed during readback"));
        }
        Ok(CheckoutReadback {
            verified_notes: plan.manifest.entries.len(),
            verified_bytes: plan.bodies.iter().map(Vec::len).sum(),
            verified_directories,
        })
    }

    pub(super) struct Published {
        plan: PrivateCheckoutPlan,
        canonical: PathBuf,
        parent: File,
        root: File,
        durability_confirmed: bool,
    }
    impl Published {
        pub(super) fn into_materialized(self) -> MaterializedPrivateCheckout {
            MaterializedPrivateCheckout {
                manifest: self.plan.manifest,
                durability_confirmed: self.durability_confirmed,
            }
        }
        pub(super) fn into_verified(
            self,
            parent_path: &Path,
        ) -> VerifiedMaterializedPrivateCheckout {
            let readback = match verify_anchored(
                &self.plan,
                parent_path,
                &self.canonical,
                &self.parent,
                &self.root,
            ) {
                Ok(report) => CheckoutPublicationReadback::Verified(report),
                Err(_) => CheckoutPublicationReadback::Unverified,
            };
            let review_digest = self.plan.digest.clone();
            VerifiedMaterializedPrivateCheckout {
                published: self.into_materialized(),
                readback,
                review_digest,
            }
        }
    }

    /// All writes happen under a freshly created, exclusively owned staging
    /// directory in the user-authorized app-private parent. A TempDir guard
    /// removes unpublished contents on error. Existing destination leaves are
    /// never opened, removed or overwritten; kernel no-replace is mandatory.
    pub(super) fn publish(plan: PrivateCheckoutPlan, parent_path: &Path) -> io::Result<Published> {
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
        Ok(Published {
            plan,
            canonical,
            parent,
            root: current_stage,
            durability_confirmed,
        })
    }
    // Native staging uses only descriptor-relative creation. Track each
    // owned entry before writing, and remove only matching inode/type entries
    // on prepublication failure. Unknown/replaced entries are left alone.
    struct OwnedEntry {
        parent: File,
        name: CString,
        metadata: Metadata,
        directory: bool,
    }
    struct OwnedStage {
        entries: Vec<OwnedEntry>,
        committed: bool,
    }
    impl OwnedStage {
        fn remember(
            &mut self,
            parent: &File,
            name: &str,
            file: &File,
            directory: bool,
        ) -> io::Result<()> {
            self.entries.push(OwnedEntry {
                parent: parent.try_clone()?,
                name: component(name)?,
                metadata: file.metadata()?,
                directory,
            });
            Ok(())
        }
        fn reopen_owned_dir(&self, parent: &File, name: &str) -> io::Result<File> {
            let identity = parent.metadata()?;
            let name_c = component(name)?;
            let entry = self
                .entries
                .iter()
                .find(|entry| {
                    entry.directory
                        && entry.name == name_c
                        && entry
                            .parent
                            .metadata()
                            .is_ok_and(|meta| same(&meta, &identity))
                })
                .ok_or_else(|| {
                    invalid("checkout staging directory is not owned by this attempt")
                })?;
            let child = open_dir(parent, name)?;
            if !same(&entry.metadata, &child.metadata()?) {
                return Err(invalid("checkout staging directory replaced"));
            }
            Ok(child)
        }

        fn verify_owned_entries(&self) -> io::Result<()> {
            for entry in &self.entries {
                let name = entry
                    .name
                    .to_str()
                    .map_err(|_| invalid("invalid checkout staging name"))?;
                let current = if entry.directory {
                    open_dir(&entry.parent, name)?
                } else {
                    open_private_read_file(&entry.parent, name)?
                };
                if !same(&entry.metadata, &current.metadata()?) {
                    return Err(invalid("checkout staging entry replaced"));
                }
            }
            Ok(())
        }

        fn create_dir(&mut self, parent: &File, name: &str) -> io::Result<File> {
            mkdir(parent, name)?;
            let dir = open_dir(parent, name)?;
            self.remember(parent, name, &dir, true)?;
            Ok(dir)
        }
        fn create_file(&mut self, parent: &File, name: &str, bytes: &[u8]) -> io::Result<()> {
            let cname = component(name)?;
            let fd = unsafe {
                libc::openat(
                    parent.as_raw_fd(),
                    cname.as_ptr(),
                    libc::O_WRONLY
                        | libc::O_CREAT
                        | libc::O_EXCL
                        | libc::O_NOFOLLOW
                        | libc::O_CLOEXEC,
                    0o600,
                )
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let mut file = unsafe { File::from_raw_fd(fd) };
            self.remember(parent, name, &file, false)?;
            let meta = file.metadata()?;
            if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o077 != 0 {
                return Err(invalid("unsafe checkout staging file"));
            }
            file.write_all(bytes)?;
            file.sync_all()
        }
    }
    fn owned_entry_current(entry: &OwnedEntry) -> bool {
        let mut raw = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe {
            libc::fstatat(
                entry.parent.as_raw_fd(),
                entry.name.as_ptr(),
                raw.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            return false;
        }
        let observed = unsafe { raw.assume_init() };
        let kind = if entry.directory {
            libc::S_IFDIR
        } else {
            libc::S_IFREG
        };
        #[allow(clippy::unnecessary_cast)]
        {
            observed.st_mode & libc::S_IFMT == kind
                && observed.st_dev as u64 == entry.metadata.dev()
                && observed.st_ino as u64 == entry.metadata.ino()
                && (entry.directory || observed.st_nlink == 1)
        }
    }

    impl Drop for OwnedStage {
        fn drop(&mut self) {
            if self.committed {
                return;
            }
            // Determine which recorded entries are still reachable through
            // the owned staging namespace. A moved/replaced ancestor makes
            // all of its descendants ineligible for cleanup, even if their
            // old parent descriptor remains open.
            let mut live_dirs = BTreeSet::new();
            let mut cleanup = Vec::with_capacity(self.entries.len());
            for (index, entry) in self.entries.iter().enumerate() {
                let parent_reachable = index == 0
                    || entry
                        .parent
                        .metadata()
                        .is_ok_and(|meta| live_dirs.contains(&(meta.dev(), meta.ino())));
                let eligible = parent_reachable && owned_entry_current(entry);
                if eligible && entry.directory {
                    live_dirs.insert((entry.metadata.dev(), entry.metadata.ino()));
                }
                cleanup.push(eligible);
            }
            for (entry, eligible) in self.entries.iter().zip(cleanup).rev() {
                if eligible && owned_entry_current(entry) {
                    // Nonrecursive rmdir only: unexpected content remains.
                    // Same-UID hostile concurrent mutation cannot be made
                    // transactionally safe by these checks; leave unknowns.
                    unsafe {
                        libc::unlinkat(
                            entry.parent.as_raw_fd(),
                            entry.name.as_ptr(),
                            if entry.directory {
                                libc::AT_REMOVEDIR
                            } else {
                                0
                            },
                        )
                    };
                }
            }
        }
    }

    pub(super) fn publish_private(
        plan: PrivateCheckoutPlan,
        authority: &crate::checkout_private_root::PrivateCheckoutRoot,
    ) -> io::Result<VerifiedMaterializedPrivateCheckout> {
        let (_, parent) = authority.verified_parent()?;
        let recheck = || {
            let (_, current) = authority.verified_parent()?;
            if !same(&parent.metadata()?, &current.metadata()?) {
                return Err(invalid("private checkout root authority changed"));
            }
            Ok(())
        };
        let mut stage = OwnedStage {
            entries: vec![],
            committed: false,
        };
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|_| invalid("checkout staging identity unavailable"))?;
        let stage_name = format!(
            ".checkout-stage-{}",
            random
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let staging = stage.create_dir(&parent, &stage_name)?;
        let mut created = BTreeSet::<String>::new();
        for (entry, body) in plan.manifest.entries.iter().zip(&plan.bodies) {
            let mut dir = staging.try_clone()?;
            let mut prefix = String::new();
            let mut parts = entry.path.split('/').peekable();
            while let Some(part) = parts.next() {
                if parts.peek().is_none() {
                    stage.create_file(&dir, part, body)?;
                    dir.sync_all()?;
                    break;
                }
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                let child = if created.insert(prefix.clone()) {
                    stage.create_dir(&dir, part)?
                } else {
                    stage.reopen_owned_dir(&dir, part)?
                };
                dir.sync_all()?;
                dir = child;
            }
        }
        stage.create_file(&staging, MANIFEST_NAME, &manifest_bytes(&plan.manifest)?)?;
        staging.sync_all()?;
        // Never intentionally publish an already-detected invalid staging
        // namespace or replaced inode. Post-rename readback is independent.
        stage.verify_owned_entries()?;
        let manifest = manifest_bytes(&plan.manifest)?;
        let mut exact = ExpectedDirectory::default();
        exact.insert(MANIFEST_NAME, &manifest)?;
        for (entry, bytes) in plan.manifest.entries.iter().zip(&plan.bodies) {
            exact.insert(entry.path(), bytes)?;
        }
        let mut observations = Vec::new();
        verify_directory(&staging, &exact, "", &mut observations)?;
        recheck_observations(&staging, &exact, &observations)?;
        stage.verify_owned_entries()?;
        recheck()?;
        if !same(
            &staging.metadata()?,
            &open_dir(&parent, &stage_name)?.metadata()?,
        ) {
            return Err(invalid("checkout staging authority changed"));
        }
        let old = component(&stage_name)?;
        let new = component(plan.manifest.destination_id())?;
        if unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                parent.as_raw_fd(),
                old.as_ptr(),
                parent.as_raw_fd(),
                new.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        stage.committed = true;
        let durability_confirmed = parent.sync_all().is_ok();
        let readback = match verify_anchored_checked(&plan, &parent, &staging, recheck) {
            Ok(report) => CheckoutPublicationReadback::Verified(report),
            Err(_) => CheckoutPublicationReadback::Unverified,
        };
        Ok(VerifiedMaterializedPrivateCheckout {
            published: MaterializedPrivateCheckout {
                manifest: plan.manifest,
                durability_confirmed,
            },
            readback,
            review_digest: plan.digest,
        })
    }

    #[cfg(test)]
    mod readback_race_tests {
        use super::*;
        use std::sync::{Arc, Barrier};

        #[test]
        fn replaced_nested_staging_directory_cannot_receive_more_selected_data() {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            fs::create_dir(&parent).unwrap();
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
            let (_, dir) = open_parent(&parent).unwrap();
            let mut stage = OwnedStage {
                entries: vec![],
                committed: false,
            };
            let staging = stage.create_dir(&dir, "stage").unwrap();
            let nested = stage.create_dir(&staging, "shared").unwrap();
            stage
                .create_file(&nested, "First.md", b"original owned note")
                .unwrap();
            let base = parent.join("stage");
            fs::rename(base.join("shared"), base.join("moved")).unwrap();
            fs::create_dir(base.join("shared")).unwrap();
            fs::set_permissions(base.join("shared"), fs::Permissions::from_mode(0o700)).unwrap();
            fs::write(base.join("shared/Keep.md"), b"not ours").unwrap();
            assert!(stage.reopen_owned_dir(&staging, "shared").is_err());
            assert!(stage.verify_owned_entries().is_err());
            drop(stage);
            assert!(!base.join("shared/Second.md").exists());
            assert_eq!(fs::read(base.join("shared/Keep.md")).unwrap(), b"not ours");
            assert_eq!(
                fs::read(base.join("moved/First.md")).unwrap(),
                b"original owned note"
            );
        }

        #[test]
        fn descriptor_stage_cleanup_leaves_replaced_and_unexpected_entries_alone() {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            fs::create_dir(&parent).unwrap();
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
            let (_, dir) = open_parent(&parent).unwrap();
            let mut stage = OwnedStage {
                entries: vec![],
                committed: false,
            };
            let child = stage.create_dir(&dir, "owned-stage").unwrap();
            stage
                .create_file(&child, "replace.md", b"original")
                .unwrap();
            stage.create_file(&child, "remove.md", b"owned").unwrap();
            let sub = parent.join("owned-stage");
            fs::rename(sub.join("replace.md"), sub.join("moved.md")).unwrap();
            fs::write(sub.join("replace.md"), b"replacement").unwrap();
            fs::write(sub.join("unexpected.md"), b"not ours").unwrap();
            drop(stage);
            assert!(!sub.join("remove.md").exists());
            assert_eq!(fs::read(sub.join("replace.md")).unwrap(), b"replacement");
            assert_eq!(fs::read(sub.join("moved.md")).unwrap(), b"original");
            assert_eq!(fs::read(sub.join("unexpected.md")).unwrap(), b"not ours");
        }

        #[test]
        fn identical_replacement_after_rename_is_published_but_unverified() {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            fs::create_dir(&parent).unwrap();
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
            // This tests the publication/readback boundary only; real Git
            // fixture integration tests establish the typed planner inputs.
            let plan = PrivateCheckoutPlan {
                manifest: CheckoutManifest {
                    version: 1,
                    partial_historical_markdown_subset: true,
                    origin: GitNoteOrigin::LocalSnapshot,
                    owner: "fixture".into(),
                    repo: "repo".into(),
                    branch: "main".into(),
                    commit_id: "1".repeat(40),
                    root_tree_id: "2".repeat(40),
                    destination_id: "copy".into(),
                    entries: vec![CheckoutManifestEntry {
                        path: "Note.md".into(),
                        blob_id: "3".repeat(40),
                        byte_count: 5,
                    }],
                },
                bodies: vec![b"note\n".to_vec()],
                digest: "test-only".into(),
            };
            let published = publish(plan, &parent).unwrap();
            fs::rename(parent.join("copy"), parent.join("moved")).unwrap();
            fs::create_dir(parent.join("copy")).unwrap();
            fs::set_permissions(parent.join("copy"), fs::Permissions::from_mode(0o700)).unwrap();
            for name in ["Note.md", MANIFEST_NAME] {
                fs::copy(
                    parent.join("moved").join(name),
                    parent.join("copy").join(name),
                )
                .unwrap();
                fs::set_permissions(
                    parent.join("copy").join(name),
                    fs::Permissions::from_mode(0o600),
                )
                .unwrap();
            }
            // Even byte-identical replacement cannot satisfy the retained
            // published inode. The success of rename is never erased.
            let result = published.into_verified(&parent);
            assert_eq!(result.readback(), &CheckoutPublicationReadback::Unverified);
            assert_eq!(fs::read(parent.join("copy/Note.md")).unwrap(), b"note\n");
            assert_eq!(fs::read(parent.join("moved/Note.md")).unwrap(), b"note\n");
        }

        #[test]
        fn nested_in_place_mutation_after_initial_pass_fails_final_recheck() {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            fs::create_dir(&parent).unwrap();
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
            let (_, dir) = open_parent(&parent).unwrap();
            mkdir(&dir, "nested").unwrap();
            let nested = open_dir(&dir, "nested").unwrap();
            write_file(&nested, "Note.md", b"reviewed exact bytes").unwrap();
            let mut expected = ExpectedDirectory::default();
            expected
                .insert("nested/Note.md", b"reviewed exact bytes")
                .unwrap();
            let mut observations = Vec::new();
            let (_, root_before) =
                verify_directory(&dir, &expected, "", &mut observations).unwrap();

            let changed = parent.join("nested/Note.md");
            let barrier = Arc::new(Barrier::new(2));
            let other = barrier.clone();
            let writer = std::thread::spawn(move || {
                other.wait();
                fs::write(changed, b"not the previously reviewed bytes").unwrap();
            });
            barrier.wait();
            writer.join().unwrap();
            // Proof of the old gap: editing a descendant in place does not
            // alter its parent's directory entry or the root metadata.
            assert!(metadata_stable(&root_before, &dir.metadata().unwrap()));
            assert!(recheck_observations(&dir, &expected, &observations).is_err());
        }

        #[test]
        fn namespace_churn_after_initial_pass_fails_final_recheck_without_reading_extras() {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            fs::create_dir(&parent).unwrap();
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
            let (_, dir) = open_parent(&parent).unwrap();
            mkdir(&dir, "nested").unwrap();
            let nested = open_dir(&dir, "nested").unwrap();
            write_file(&nested, "Note.md", b"reviewed exact bytes").unwrap();
            let mut expected = ExpectedDirectory::default();
            expected
                .insert("nested/Note.md", b"reviewed exact bytes")
                .unwrap();
            let mut observations = Vec::new();
            verify_directory(&dir, &expected, "", &mut observations).unwrap();

            let extra = parent.join("nested/Unexpected.md");
            let barrier = Arc::new(Barrier::new(2));
            let other = barrier.clone();
            let extra_path = extra.clone();
            let writer = std::thread::spawn(move || {
                other.wait();
                fs::write(extra_path, b"not selected").unwrap();
            });
            barrier.wait();
            writer.join().unwrap();
            assert!(recheck_observations(&dir, &expected, &observations).is_err());
            assert_eq!(fs::read(extra).unwrap(), b"not selected");
        }
    }
}
