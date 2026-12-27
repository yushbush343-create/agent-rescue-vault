//! Typed, read-only Git snapshot source binding and one-shot note review.
//!
//! Remote evidence is created only by the explicit anonymous GitHub shallow
//! transport path. Local decoded packs always receive LocalSnapshot evidence,
//! irrespective of caller labels. Content is never interpreted as instructions
//! or a destination path. There are no filesystem writes, background fetches,
//! synchronization, or provider claims in this module.
use crate::{
    git_fetch::DecodedPack,
    git_note_review::{ApprovedGitNote, GitNoteOrigin, GitNoteReview, GitNoteSelection},
    git_remote::{is_credential_shaped_git_label, validate_github_repository_labels},
    git_tree::{VerifiedTreeSnapshot, validate_wanted_tree},
    git_write_plan::{
        GitCommitReview, GitNoteWritePlan, GitNoteWriteSelection, prepare_git_note_write_plan,
    },
    memory_library::validate_source_path,
};
use std::io;

/// The immutable scope of a selected snapshot. Origin describes how the
/// snapshot was obtained, not a signed proof of repository ownership, nor a
/// guarantee that the branch still points at this commit later.
pub struct GitSnapshotSource {
    origin: GitNoteOrigin,
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
}
impl GitSnapshotSource {
    pub fn origin(&self) -> GitNoteOrigin {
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
}

/// A bounded, immutable selected tree and its exact object snapshot. Private
/// construction prevents turning arbitrary user labels into remote evidence.
///
/// ```compile_fail
/// use rescue_core::git_public_snapshot::GitSnapshotSource;
/// use rescue_core::git_note_review::GitNoteOrigin;
/// let _forged = GitSnapshotSource {
///     origin: GitNoteOrigin::PublicGitHubShallowFetch,
///     owner: "owner".into(), repo: "repo".into(), branch: "main".into(),
///     commit_id: "a".repeat(40),
/// };
/// ```
#[cfg_attr(
    feature = "authenticated-git",
    doc = r#"
An approved authenticated note is a distinct read artifact, not a checkout
snapshot, even when its owner, repository, branch and object IDs match.

```compile_fail
use rescue_core::{git_authenticated_transport::ApprovedAuthenticatedGitNote,
    git_checkout_rehearsal::prepare_private_checkout};
fn cannot_checkout(note: &ApprovedAuthenticatedGitNote) {
    let _ = prepare_private_checkout(note, note.commit_id(), "review-001", &[]);
}
```
"#
)]
/// A private memory copy is likewise not a checkout snapshot:
/// ```compile_fail
/// use rescue_core::{memory_library::LibraryNote, git_checkout_rehearsal::prepare_private_checkout};
/// fn cannot_checkout(note: &LibraryNote) {
///     let _ = prepare_private_checkout(note, &"a".repeat(40), "review-001", &[]);
/// }
/// ```
pub struct VerifiedPublicGitSnapshot {
    source: GitSnapshotSource,
    snapshot: VerifiedTreeSnapshot,
    pack: DecodedPack,
}

/// Retains the exact immutable pack and root tree used to review one blob.
/// Consuming approval cannot re-label origin, change path, or choose another
/// object. It creates an approved local artifact only, never an import.
pub struct PublicGitNoteCandidate {
    snapshot: VerifiedPublicGitSnapshot,
    review: GitNoteReview,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn valid_oid(id: &str) -> bool {
    id.len() == 40
        && !id.bytes().all(|b| b == b'0')
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn validate_identity(owner: &str, repo: &str, branch: &str, commit: &str) -> io::Result<()> {
    validate_github_repository_labels(owner, repo)?;
    if branch.is_empty()
        || branch.len() > 245
        || !branch.is_ascii()
        || branch.chars().any(char::is_control)
        || gix_validate::reference::name(format!("refs/heads/{branch}").as_bytes().into()).is_err()
    {
        return Err(invalid("invalid reviewed Git branch"));
    }
    if !valid_oid(commit) {
        return Err(invalid("invalid reviewed Git commit ID"));
    }
    Ok(())
}
fn validate_note_identity(path: &str, blob: &str) -> io::Result<()> {
    validate_source_path(path).map_err(|_| invalid("invalid reviewed Git Markdown path"))?;
    if is_credential_shaped_git_label(path) {
        return Err(invalid("credential-like Git Markdown path"));
    }
    if !valid_oid(blob) {
        return Err(invalid("invalid reviewed Git blob ID"));
    }
    Ok(())
}

impl VerifiedPublicGitSnapshot {
    /// Construct an explicitly local, content-verified fixture/snapshot.
    /// Repository/branch strings are labels, never remote attestation.
    pub fn from_local_snapshot(
        pack: DecodedPack,
        owner: &str,
        repo: &str,
        branch: &str,
        reviewed_oid: &str,
    ) -> io::Result<Self> {
        Self::bind(
            pack,
            owner,
            repo,
            branch,
            reviewed_oid,
            GitNoteOrigin::LocalSnapshot,
        )
    }

    fn bind(
        pack: DecodedPack,
        owner: &str,
        repo: &str,
        branch: &str,
        reviewed_oid: &str,
        origin: GitNoteOrigin,
    ) -> io::Result<Self> {
        validate_identity(owner, repo, branch, reviewed_oid)?;
        if origin == GitNoteOrigin::PublicGitHubShallowFetch
            && [owner, repo, branch]
                .into_iter()
                .any(is_credential_shaped_git_label)
        {
            return Err(invalid("credential-like Git snapshot source label"));
        }
        if pack.wanted_commit() != reviewed_oid {
            return Err(invalid(
                "reviewed Git commit does not match fetched snapshot",
            ));
        }
        if origin == GitNoteOrigin::PublicGitHubShallowFetch
            && pack.shallow_tip() != Some(reviewed_oid)
        {
            return Err(invalid("public Git snapshot lacks exact shallow boundary"));
        }
        let snapshot = validate_wanted_tree(&pack)?;
        if snapshot.commit_id() != reviewed_oid {
            return Err(invalid("reviewed Git tree commit does not match snapshot"));
        }
        let source = GitSnapshotSource {
            origin,
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            branch: branch.to_owned(),
            commit_id: reviewed_oid.to_owned(),
        };
        Ok(Self {
            source,
            snapshot,
            pack,
        })
    }

    pub fn source(&self) -> &GitSnapshotSource {
        &self.source
    }
    pub fn snapshot(&self) -> &VerifiedTreeSnapshot {
        &self.snapshot
    }

    fn selection<'a>(&'a self, path: &'a str, blob: &'a str) -> GitNoteSelection<'a> {
        GitNoteSelection {
            owner: &self.source.owner,
            repo: &self.source.repo,
            branch: &self.source.branch,
            commit_id: &self.source.commit_id,
            path,
            blob_id: blob,
        }
    }

    /// Internal exact selected note bytes for isolated checkout rehearsal.
    /// No arbitrary blob access: both exact eligible path and ID must match.
    pub(crate) fn selected_note_bytes(&self, path: &str, blob: &str) -> io::Result<&[u8]> {
        validate_note_identity(path, blob)?;
        let note = self
            .snapshot
            .markdown()
            .binary_search_by(|entry| entry.path().cmp(path))
            .ok()
            .map(|index| &self.snapshot.markdown()[index])
            .filter(|entry| entry.object_id() == blob)
            .ok_or_else(|| invalid("selected checkout path/blob is not eligible"))?;
        let body = self
            .pack
            .get(blob)
            .filter(|object| object.kind() == crate::git_fetch::PackObjectKind::Blob)
            .ok_or_else(|| invalid("selected checkout blob missing"))?
            .as_bytes();
        if body.len() != note.byte_count() {
            return Err(invalid("selected checkout blob length changed"));
        }
        Ok(body)
    }

    /// Build an inert replacement plan from this exact historical snapshot,
    /// never exposing the underlying pack or accepting alternate repo labels.
    /// This is not authenticated destination evidence or a live branch lease.
    pub(crate) fn prepare_replacement(
        &self,
        path: &str,
        old_blob: &str,
        body: &str,
        review: &GitCommitReview<'_>,
    ) -> io::Result<GitNoteWritePlan> {
        prepare_git_note_write_plan(
            &self.pack,
            GitNoteWriteSelection {
                owner: self.source.owner(),
                repo: self.source.repo(),
                branch: self.source.branch(),
                reviewed_old_commit: self.source.commit_id(),
                path,
                reviewed_old_blob: old_blob,
            },
            body,
            *review,
        )
    }

    /// Consume the immutable selected snapshot and bind exactly one path and
    /// blob ID from the verified tree. No alternative matching by title/name.
    pub fn select_note(self, path: &str, blob_id: &str) -> io::Result<PublicGitNoteCandidate> {
        validate_note_identity(path, blob_id)?;
        let review = GitNoteReview::prepare_bound(&self.pack, &self.source, path, blob_id)?;
        Ok(PublicGitNoteCandidate {
            snapshot: self,
            review,
        })
    }
}

impl PublicGitNoteCandidate {
    /// Offline fixture/snapshot constructor. Always marked LocalSnapshot, even
    /// if the pack itself contains a valid shallow boundary or caller labels
    /// match a real repository. No remote transport is used.
    pub fn from_local_snapshot(
        pack: DecodedPack,
        selection: GitNoteSelection<'_>,
    ) -> io::Result<Self> {
        let snapshot = VerifiedPublicGitSnapshot::from_local_snapshot(
            pack,
            selection.owner,
            selection.repo,
            selection.branch,
            selection.commit_id,
        )?;
        snapshot.select_note(selection.path, selection.blob_id)
    }

    pub fn review(&self) -> &GitNoteReview {
        &self.review
    }

    /// Revalidate using the retained immutable source and exact selected blob,
    /// never caller-supplied replacement identity. This is not a network refresh.
    pub fn confirm(self, approved_digest: &str) -> io::Result<ApprovedGitNote> {
        let path = self.review.source().path().to_owned();
        let blob = self.review.source().blob_id().to_owned();
        let selection = self.snapshot.selection(&path, &blob);
        self.review
            .confirm(&self.snapshot.pack, selection, approved_digest)
    }
}

/// Explicit anonymous, depth-one retrieval from the reviewed public GitHub
/// repository/branch/commit. A newly advertised tip must match before
/// upload-pack; the transport and decoder must verify the exact shallow tip,
/// and the selected commit tree must validate. No fallback to full history.
#[cfg(feature = "remote-https")]
pub fn fetch_public_git_snapshot(
    owner: &str,
    repo: &str,
    branch: &str,
    oid: &str,
) -> Result<VerifiedPublicGitSnapshot, Box<dyn std::error::Error>> {
    use crate::git_fetch::decode_fetch_pack;
    use crate::git_fetch_transport::fetch_public_shallow_pack;

    validate_identity(owner, repo, branch, oid)?;
    if [owner, repo, branch]
        .into_iter()
        .any(is_credential_shaped_git_label)
    {
        return Err(invalid("credential-like Git snapshot source label").into());
    }
    let response = fetch_public_shallow_pack(owner, repo, branch, oid)?;
    let pack = decode_fetch_pack(response.request(), &response.envelope()?)?;
    Ok(VerifiedPublicGitSnapshot::bind(
        pack,
        owner,
        repo,
        branch,
        oid,
        GitNoteOrigin::PublicGitHubShallowFetch,
    )?)
}

/// Fetch and independently validate the current advertised reviewed tip, then
/// select exactly the supplied Markdown path and canonical blob ID. Invalid
/// selection syntax is rejected before any connection. Body review and
/// consuming confirmation are separate from this network operation.
#[cfg(feature = "remote-https")]
pub fn fetch_public_git_note(
    owner: &str,
    repo: &str,
    branch: &str,
    oid: &str,
    path: &str,
    blob_id: &str,
) -> Result<PublicGitNoteCandidate, Box<dyn std::error::Error>> {
    validate_note_identity(path, blob_id)?;
    Ok(fetch_public_git_snapshot(owner, repo, branch, oid)?.select_note(path, blob_id)?)
}

#[cfg(test)]
mod comparison_origin_tests {
    use super::*;
    use crate::{
        git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
        git_snapshot_compare::compare_git_snapshots,
    };

    #[test]
    fn identical_local_labels_and_commit_do_not_override_origin_mismatch() {
        fn fixture() -> DecodedPack {
            let ad = include_bytes!("../tests/fixtures/upload-pack/shallow-advertisement.bin");
            let response = include_bytes!("../tests/fixtures/upload-pack/shallow-response.bin");
            let request = prepare_shallow_branch_fetch(ad, "main").unwrap();
            let envelope = verify_fetch_envelope(&request, response).unwrap();
            decode_fetch_pack(&request, &envelope).unwrap()
        }
        let pack = fixture();
        let oid = pack.wanted_commit().to_owned();
        let local = VerifiedPublicGitSnapshot::from_local_snapshot(
            pack,
            "fixture-owner",
            "fixture-repo",
            "main",
            &oid,
        )
        .unwrap();
        // An ephemeral test-only synthetic origin verifies the comparison
        // guard. This does not assert a real transport happened, grant source
        // identity to caller labels, or expose a remote-origin constructor.
        let synthetic = VerifiedPublicGitSnapshot::bind(
            fixture(),
            "fixture-owner",
            "fixture-repo",
            "main",
            &oid,
            GitNoteOrigin::PublicGitHubShallowFetch,
        )
        .unwrap();
        assert!(compare_git_snapshots(&local, &synthetic, &oid, &oid).is_err());
        assert!(compare_git_snapshots(&synthetic, &local, &oid, &oid).is_err());
    }
}

#[cfg(all(test, feature = "authenticated-git"))]
#[path = "../tests/support/qa30_checkout_authenticated_identity.rs"]
mod authenticated_checkout_identity_tests;
