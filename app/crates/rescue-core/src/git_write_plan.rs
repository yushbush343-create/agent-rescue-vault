//! Offline exact single-note Git write planning. This module never opens a
//! repository, accesses credentials, writes files, contacts a service,
//! builds a receive-pack request or executes a ref update. A plan is based on
//! a caller-labelled content-verified old snapshot, not remote authority.
//! A consuming review confirmation yields an in-memory one-parent intent
//! only; a future separately authorized transport must independently verify
//! the destination, branch lease and permissions at execution time.
use crate::{
    git_fetch::{DecodedPack, MAX_OBJECT_BYTES, PackObjectKind},
    git_remote::{is_credential_shaped_git_label, public_github_endpoint},
    git_tree::{MAX_TREE_DEPTH, validate_wanted_tree},
    memory_library::{MAX_NOTE_BYTES, validate_source_path},
};
use serde::Serialize;
use std::io;

pub const MAX_WRITE_PLAN_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_WRITE_PLAN_OBJECTS: usize = MAX_TREE_DEPTH + 2;
const MAX_AUTHOR_NAME_BYTES: usize = 128;
const MAX_AUTHOR_EMAIL_BYTES: usize = 254;
const MAX_COMMIT_MESSAGE_BYTES: usize = 512;

/// The currently reviewed existing regular Markdown blob in the old tip.
/// Repository labels are not independently attested by a decoded pack.
#[derive(Clone, Copy)]
pub struct GitNoteWriteSelection<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub branch: &'a str,
    pub reviewed_old_commit: &'a str,
    pub path: &'a str,
    pub reviewed_old_blob: &'a str,
}

/// Explicit commit metadata. The author and committer use this same labelled
/// identity, not a provider-authenticated identity or implicit user default.
#[derive(Clone, Copy)]
pub struct GitCommitReview<'a> {
    pub author_name: &'a str,
    pub author_email: &'a str,
    pub unix_seconds: i64,
    pub timezone: &'a str,
    pub message: &'a str,
}

/// Caller-supplied current observation to compare with the exact old lease.
/// This is not proof of live server freshness; it is a review-time guard.
#[derive(Clone, Copy)]
pub struct GitWriteLease<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub branch: &'a str,
    pub observed_tip: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitWriteObjectKind {
    Blob,
    Tree,
    Commit,
}
impl GitWriteObjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blob => "blob",
            Self::Tree => "tree",
            Self::Commit => "commit",
        }
    }
}

/// Canonical new Git object bytes. Object content is sensitive/untrusted and
/// receives no Debug or Serialize representation. This is not a Git pack.
pub struct GitWriteObject {
    kind: GitWriteObjectKind,
    oid: String,
    body: Vec<u8>,
}
impl GitWriteObject {
    pub fn kind(&self) -> GitWriteObjectKind {
        self.kind
    }
    pub fn object_id(&self) -> &str {
        &self.oid
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.body
    }
}

/// Non-executable, serializable metadata for exactly one existing branch
/// update intent. No forces, deletions or new branches. It does not serialize
/// any note body, commit message, private object bytes or credentials; a
/// serialized copy cannot be deserialized into an approved intent.
///
/// ```compile_fail
/// use rescue_core::git_write_plan::GitRefUpdateIntent;
/// fn forge(json: &str) {
///     let _: GitRefUpdateIntent = serde_json::from_str(json).unwrap();
/// }
/// ```
#[derive(Serialize)]
pub struct GitRefUpdateIntent {
    owner: String,
    repo: String,
    branch: String,
    reference: String,
    old_oid: String,
    new_oid: String,
    force: bool,
    delete: bool,
    create: bool,
}
impl GitRefUpdateIntent {
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn repo(&self) -> &str {
        &self.repo
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn reference(&self) -> &str {
        &self.reference
    }
    pub fn old_oid(&self) -> &str {
        &self.old_oid
    }
    pub fn new_oid(&self) -> &str {
        &self.new_oid
    }
    pub fn force(&self) -> bool {
        self.force
    }
    pub fn delete(&self) -> bool {
        self.delete
    }
    pub fn create(&self) -> bool {
        self.create
    }
}

/// The exact byte review plus proposed object IDs. No Clone/Debug/Serialize:
/// confirmation consumes this immutable artifact and requires the retained
/// review digest plus same destination/old-tip observation.
pub struct GitNoteWritePlan {
    intent: GitRefUpdateIntent,
    path: String,
    old_blob: String,
    new_blob: String,
    root_before: String,
    root_after: String,
    objects: Vec<GitWriteObject>,
    digest: String,
}

/// Approved in-memory intent only, not permission to send it automatically.
/// No execution interface, credentials, pack, wire request or Deserialize.
pub struct ApprovedGitWriteIntent(GitNoteWritePlan);

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn valid_oid(oid: &str) -> bool {
    oid.len() == 40
        && !oid.bytes().all(|b| b == b'0')
        && oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_selection(selection: GitNoteWriteSelection<'_>) -> io::Result<()> {
    if selection.owner.len() > 100
        || selection.repo.len() > 100
        || selection.branch.is_empty()
        || selection.branch.len() > 245
        || !selection.branch.is_ascii()
        || selection.branch.chars().any(char::is_control)
        || is_credential_shaped_git_label(selection.owner)
        || is_credential_shaped_git_label(selection.repo)
        || is_credential_shaped_git_label(selection.branch)
        || gix_validate::reference::name(
            format!("refs/heads/{}", selection.branch).as_bytes().into(),
        )
        .is_err()
        || !valid_oid(selection.reviewed_old_commit)
        || !valid_oid(selection.reviewed_old_blob)
    {
        return Err(invalid(
            "invalid reviewed Git write destination or object ID",
        ));
    }
    public_github_endpoint(selection.owner, selection.repo)?;
    validate_source_path(selection.path).map_err(|_| invalid("invalid reviewed Git Markdown path"))
}

fn validate_body(body: &str) -> io::Result<()> {
    if body.len() > MAX_NOTE_BYTES
        || body.trim_start_matches('\u{feff}').trim().is_empty()
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err(invalid(
            "invalid or excessive reviewed Markdown replacement",
        ));
    }
    Ok(())
}

fn validate_commit_review(review: GitCommitReview<'_>) -> io::Result<()> {
    let email = review.author_email;
    let email_parts = email.split_once('@');
    let zone = review.timezone.as_bytes();
    if review.author_name.is_empty()
        || review.author_name.len() > MAX_AUTHOR_NAME_BYTES
        || review.author_name.trim() != review.author_name
        || review
            .author_name
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>'))
        || is_credential_shaped_git_label(review.author_name)
        || email.len() > MAX_AUTHOR_EMAIL_BYTES
        || !email
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'<' | b'>'))
        || !email_parts.is_some_and(|(name, domain)| {
            !name.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
        || is_credential_shaped_git_label(email)
        || !(0..=253402300799).contains(&review.unix_seconds)
        || zone.len() != 5
        || !matches!(zone[0], b'+' | b'-')
        || !zone[1..].iter().all(u8::is_ascii_digit)
        || (zone[1] - b'0') * 10 + zone[2] - b'0' > 23
        || (zone[3] - b'0') * 10 + zone[4] - b'0' > 59
        || review.message.len() > MAX_COMMIT_MESSAGE_BYTES
        || review.message.trim().is_empty()
        || review
            .message
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(invalid("invalid or excessive reviewed Git commit metadata"));
    }
    Ok(())
}

fn object_id(kind: GitWriteObjectKind, body: &[u8]) -> io::Result<String> {
    let mut hash = gix_hash::hasher(gix_hash::Kind::Sha1);
    hash.update(format!("{} {}\0", kind.as_str(), body.len()).as_bytes());
    hash.update(body);
    let id = hash
        .try_finalize()
        .map_err(|_| invalid("Git object hash calculation failed"))?
        .to_string();
    if !valid_oid(&id) {
        return Err(invalid("unexpected Git object ID"));
    }
    Ok(id)
}

#[derive(Default)]
struct GeneratedObjects {
    objects: Vec<GitWriteObject>,
    total: usize,
}
impl GeneratedObjects {
    fn check_capacity(&self, bytes: usize) -> io::Result<()> {
        if bytes > MAX_OBJECT_BYTES
            || self.objects.len() >= MAX_WRITE_PLAN_OBJECTS
            || self
                .total
                .checked_add(bytes)
                .is_none_or(|total| total > MAX_WRITE_PLAN_BYTES)
        {
            return Err(invalid("Git write plan object or byte budget exceeded"));
        }
        Ok(())
    }

    fn push(&mut self, kind: GitWriteObjectKind, body: Vec<u8>) -> io::Result<String> {
        self.check_capacity(body.len())?;
        let oid = object_id(kind, &body)?;
        if self.objects.iter().any(|object| object.oid == oid) {
            return Err(invalid("duplicate generated Git object ID"));
        }
        self.total += body.len();
        self.objects.push(GitWriteObject {
            kind,
            oid: oid.clone(),
            body,
        });
        Ok(oid)
    }
}

/// Return a verified entry's exact 20-byte object pointer location. Tree
/// graph validation has already checked ordering/names/modes/IDs; this
/// second bounded scan preserves every other byte, including entry modes.
fn find_entry<'a>(tree: &'a [u8], name: &str) -> io::Result<(&'a [u8], usize, String)> {
    let mut offset = 0usize;
    while offset < tree.len() {
        let mode_len = tree[offset..]
            .iter()
            .position(|b| *b == b' ')
            .ok_or_else(|| invalid("invalid Git write tree entry"))?;
        let mode_end = offset + mode_len;
        let name_start = mode_end + 1;
        let name_len = tree[name_start..]
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| invalid("invalid Git write tree name"))?;
        let name_end = name_start + name_len;
        let oid_offset = name_end + 1;
        let end = oid_offset
            .checked_add(20)
            .filter(|n| *n <= tree.len())
            .ok_or_else(|| invalid("invalid Git write tree object pointer"))?;
        if &tree[name_start..name_end] == name.as_bytes() {
            let raw_id = gix_hash::ObjectId::try_from(&tree[oid_offset..end])
                .map_err(|_| invalid("invalid Git write tree object pointer"))?;
            return Ok((&tree[offset..mode_end], oid_offset, raw_id.to_string()));
        }
        offset = end;
    }
    Err(invalid("reviewed Git path does not exist in old tree"))
}

fn rewrite_tree(
    pack: &DecodedPack,
    tree_id: &str,
    parts: &[&str],
    old_blob: &str,
    new_blob: &str,
    generated: &mut GeneratedObjects,
) -> io::Result<String> {
    if parts.is_empty() || parts.len() > MAX_TREE_DEPTH {
        return Err(invalid("Git write path depth invalid"));
    }
    let tree = pack
        .get(tree_id)
        .filter(|obj| obj.kind() == PackObjectKind::Tree)
        .ok_or_else(|| invalid("missing reviewed Git tree"))?
        .as_bytes();
    let (mode, offset, previous) = find_entry(tree, parts[0])?;
    let replacement = if parts.len() == 1 {
        if !matches!(mode, b"100644" | b"100755") || previous != old_blob {
            return Err(invalid("reviewed old Git Markdown entry changed"));
        }
        new_blob.to_owned()
    } else {
        if mode != b"40000" {
            return Err(invalid("reviewed Git parent path is not a directory"));
        }
        rewrite_tree(pack, &previous, &parts[1..], old_blob, new_blob, generated)?
    };
    generated.check_capacity(tree.len())?;
    let id = gix_hash::ObjectId::from_hex(replacement.as_bytes())
        .map_err(|_| invalid("invalid replacement Git object pointer"))?;
    let mut result = tree.to_vec();
    result[offset..offset + 20].copy_from_slice(id.as_slice());
    generated.push(GitWriteObjectKind::Tree, result)
}

impl GitNoteWritePlan {
    pub fn intent(&self) -> &GitRefUpdateIntent {
        &self.intent
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn old_blob_id(&self) -> &str {
        &self.old_blob
    }
    pub fn new_blob_id(&self) -> &str {
        &self.new_blob
    }
    pub fn root_before(&self) -> &str {
        &self.root_before
    }
    pub fn root_after(&self) -> &str {
        &self.root_after
    }
    pub fn objects(&self) -> &[GitWriteObject] {
        &self.objects
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn replacement_body(&self) -> &str {
        // All fields are private and only the validated UTF-8 blob is first.
        std::str::from_utf8(self.objects[0].as_bytes()).expect("validated replacement UTF-8")
    }

    fn compute_digest(&self) -> String {
        let mut hash = blake3::Hasher::new();
        let mut frame = |data: &[u8]| {
            hash.update(&(data.len() as u64).to_be_bytes());
            hash.update(data);
        };
        frame(b"agent-rescue/git-note-write-plan/v1");
        for label in [
            self.intent.owner(),
            self.intent.repo(),
            self.intent.branch(),
            self.intent.reference(),
            self.intent.old_oid(),
            self.intent.new_oid(),
            self.path(),
            self.old_blob_id(),
            self.new_blob_id(),
            self.root_before(),
            self.root_after(),
        ] {
            frame(label.as_bytes());
        }
        frame(&[
            u8::from(self.intent.force),
            u8::from(self.intent.delete),
            u8::from(self.intent.create),
        ]);
        frame(&(self.objects.len() as u64).to_be_bytes());
        for object in &self.objects {
            frame(object.kind().as_str().as_bytes());
            frame(object.object_id().as_bytes());
            frame(object.as_bytes());
        }
        hash.finalize().to_hex().to_string()
    }

    /// Consume only after exact plan review. Caller must provide the exact
    /// currently observed destination/tip. This is not proof of a network
    /// lease and cannot itself execute or authorize an eventual ref update.
    pub fn confirm(
        self,
        approved_digest: &str,
        lease: GitWriteLease<'_>,
    ) -> io::Result<ApprovedGitWriteIntent> {
        if self.digest != approved_digest || self.compute_digest() != self.digest {
            return Err(invalid("Git write plan approval digest mismatch"));
        }
        if self.intent.owner != lease.owner
            || self.intent.repo != lease.repo
            || self.intent.branch != lease.branch
            || self.intent.old_oid != lease.observed_tip
        {
            return Err(invalid("reviewed Git branch lease changed"));
        }
        Ok(ApprovedGitWriteIntent(self))
    }
}
impl ApprovedGitWriteIntent {
    pub fn intent(&self) -> &GitRefUpdateIntent {
        self.0.intent()
    }
    pub fn objects(&self) -> &[GitWriteObject] {
        self.0.objects()
    }
    pub fn digest(&self) -> &str {
        self.0.digest()
    }
    pub fn path(&self) -> &str {
        self.0.path()
    }
    pub fn old_blob_id(&self) -> &str {
        self.0.old_blob_id()
    }
    pub fn new_blob_id(&self) -> &str {
        self.0.new_blob_id()
    }
    pub fn root_before(&self) -> &str {
        self.0.root_before()
    }
    pub fn root_after(&self) -> &str {
        self.0.root_after()
    }
}

/// Construct the exact canonical replacement blob, changed ancestor tree
/// objects and one commit whose sole parent is the reviewed old branch tip.
/// Only existing eligible regular Markdown notes can be replaced. All other
/// tree pointers, paths, modes and bytes remain identical. No noop, deletion,
/// creation of a note/branch, merge commit, force update or remote operation.
pub fn prepare_git_note_write_plan(
    pack: &DecodedPack,
    selection: GitNoteWriteSelection<'_>,
    body: &str,
    review: GitCommitReview<'_>,
) -> io::Result<GitNoteWritePlan> {
    validate_selection(selection)?;
    validate_body(body)?;
    validate_commit_review(review)?;
    if pack.wanted_commit() != selection.reviewed_old_commit {
        return Err(invalid("reviewed old Git branch commit changed"));
    }
    let snapshot = validate_wanted_tree(pack)?;
    let selected = snapshot
        .markdown()
        .binary_search_by(|entry| entry.path().cmp(selection.path))
        .ok()
        .map(|i| &snapshot.markdown()[i])
        .filter(|entry| entry.object_id() == selection.reviewed_old_blob)
        .ok_or_else(|| {
            invalid("reviewed Git Markdown path/blob is not eligible in old snapshot")
        })?;
    let old = pack
        .get(selected.object_id())
        .filter(|obj| obj.kind() == PackObjectKind::Blob)
        .ok_or_else(|| invalid("reviewed Git blob missing"))?;
    if old.as_bytes() == body.as_bytes() {
        return Err(invalid("Git replacement is unchanged"));
    }
    let root_before = snapshot.root_tree_id().to_owned();
    let mut generated = GeneratedObjects::default();
    let new_blob = generated.push(GitWriteObjectKind::Blob, body.as_bytes().to_vec())?;
    if new_blob == selection.reviewed_old_blob {
        return Err(invalid("Git replacement object ID did not change"));
    }
    let parts: Vec<_> = selection.path.split('/').collect();
    let root_after = rewrite_tree(
        pack,
        &root_before,
        &parts,
        selection.reviewed_old_blob,
        &new_blob,
        &mut generated,
    )?;
    if root_after == root_before {
        return Err(invalid("Git replacement tree did not change"));
    }
    let identity = format!(
        "{} <{}> {} {}",
        review.author_name, review.author_email, review.unix_seconds, review.timezone
    );
    let mut commit = format!(
        "tree {root_after}\nparent {}\nauthor {identity}\ncommitter {identity}\n\n{}",
        selection.reviewed_old_commit, review.message,
    );
    if !commit.ends_with('\n') {
        commit.push('\n');
    }
    let new_commit = generated.push(GitWriteObjectKind::Commit, commit.into_bytes())?;
    if new_commit == selection.reviewed_old_commit {
        return Err(invalid("Git replacement commit did not change"));
    }
    let intent = GitRefUpdateIntent {
        owner: selection.owner.to_owned(),
        repo: selection.repo.to_owned(),
        branch: selection.branch.to_owned(),
        reference: format!("refs/heads/{}", selection.branch),
        old_oid: selection.reviewed_old_commit.to_owned(),
        new_oid: new_commit,
        force: false,
        delete: false,
        create: false,
    };
    let mut plan = GitNoteWritePlan {
        intent,
        path: selection.path.to_owned(),
        old_blob: selection.reviewed_old_blob.to_owned(),
        new_blob,
        root_before,
        root_after,
        objects: generated.objects,
        digest: String::new(),
    };
    plan.digest = plan.compute_digest();
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_object_count_and_cumulative_byte_limits_are_independent() {
        let mut bytes = GeneratedObjects::default();
        bytes
            .push(GitWriteObjectKind::Tree, vec![0; MAX_WRITE_PLAN_BYTES])
            .unwrap();
        assert!(bytes.check_capacity(1).is_err());

        let mut count = GeneratedObjects::default();
        for n in 0..MAX_WRITE_PLAN_OBJECTS {
            count
                .push(GitWriteObjectKind::Blob, n.to_be_bytes().to_vec())
                .unwrap();
        }
        assert!(count.check_capacity(0).is_err());
    }
}
