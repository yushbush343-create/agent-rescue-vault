//! Read-only comparison of two independently validated, explicitly reviewed
//! Git snapshot tips. Compares exactly eligible Markdown paths and canonical
//! blob IDs, not Git history, ancestry, working-tree status, file contents,
//! rename detection, or conflict resolution. No network or filesystem access.
use crate::{
    git_note_review::GitNoteOrigin,
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_tree::{MAX_TREE_ENTRIES, MAX_TREE_TOTAL_PATH_BYTES, MarkdownPath},
};
use std::{cmp::Ordering, io};

/// Union of two separately bounded validated trees.
pub const MAX_COMPARISON_PATHS: usize = MAX_TREE_ENTRIES * 2;
const MAX_COMPARISON_PATH_BYTES: usize = MAX_TREE_TOTAL_PATH_BYTES * 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitNoteChangeKind {
    /// The exact path is newly present and eligible in the newer snapshot.
    Added,
    /// Canonical eligible blob ID changed at the same exact path.
    Modified,
    /// The exact path is absent in the newer verified snapshot. This is not
    /// permission to delete a local copy or any filesystem path.
    Deleted,
    /// Same exact eligible path and content-addressed blob ID.
    Unchanged,
    /// Exact path existed but was ineligible before. No previous blob ID
    /// or skipped content is disclosed.
    BecameEligible,
    /// Exact path remains present but is no longer an eligible Markdown file.
    /// Never infer deletion from a skipped/unsupported object.
    BecameIneligible,
}

/// An eligible path present on at least one side of the comparison.
/// Skipped paths that are ineligible on both sides are not disclosed.
pub struct GitNoteChange {
    path: String,
    kind: GitNoteChangeKind,
    before_blob_id: Option<String>,
    after_blob_id: Option<String>,
}
impl GitNoteChange {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn kind(&self) -> GitNoteChangeKind {
        self.kind
    }
    pub fn before_blob_id(&self) -> Option<&str> {
        self.before_blob_id.as_deref()
    }
    pub fn after_blob_id(&self) -> Option<&str> {
        self.after_blob_id.as_deref()
    }
}

/// Deterministic summary of the immutable report. The six change counts sum
/// to total; skipped values count ineligible regular-file candidates in each
/// input snapshot and are not extra change rows or deletion counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitSnapshotComparisonSummary {
    pub added: usize,
    pub modified: usize,
    pub deleted: usize,
    pub unchanged: usize,
    pub became_eligible: usize,
    pub became_ineligible: usize,
    pub before_skipped: usize,
    pub after_skipped: usize,
    pub total: usize,
}

/// Bounded metadata only. LocalSnapshot origin describes matching caller
/// labels on two content-verified packs, not independently attested repository
/// identity. PublicGitHubShallowFetch means both snapshots came through the
/// typed anonymous fetch path; this result does not prove ancestry, live ref
/// freshness, synchronization, or authorization to update a vault.
pub struct GitSnapshotComparison {
    origin: GitNoteOrigin,
    owner: String,
    repo: String,
    branch: String,
    before_commit: String,
    after_commit: String,
    before_skipped_count: usize,
    after_skipped_count: usize,
    changes: Vec<GitNoteChange>,
}
impl GitSnapshotComparison {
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
    pub fn before_commit(&self) -> &str {
        &self.before_commit
    }
    pub fn after_commit(&self) -> &str {
        &self.after_commit
    }
    /// Number of ineligible .md regular-file candidates on the older side.
    /// Skipped bodies/paths are never part of the report.
    pub fn before_skipped_count(&self) -> usize {
        self.before_skipped_count
    }
    /// Number of ineligible .md regular-file candidates on the newer side.
    pub fn after_skipped_count(&self) -> usize {
        self.after_skipped_count
    }
    /// Stable ascending path order; exact path identity, no rename inference.
    /// Case-only changes remain distinct Git paths, never a local delete action.
    pub fn changes(&self) -> &[GitNoteChange] {
        &self.changes
    }
    pub fn count(&self, kind: GitNoteChangeKind) -> usize {
        self.changes.iter().filter(|row| row.kind == kind).count()
    }

    /// Count all categories in one pass over the same bounded report rows.
    /// No skipped object IDs, names, or content are included.
    pub fn summary(&self) -> GitSnapshotComparisonSummary {
        let mut summary = GitSnapshotComparisonSummary {
            added: 0,
            modified: 0,
            deleted: 0,
            unchanged: 0,
            became_eligible: 0,
            became_ineligible: 0,
            before_skipped: self.before_skipped_count,
            after_skipped: self.after_skipped_count,
            total: self.changes.len(),
        };
        for row in &self.changes {
            match row.kind {
                GitNoteChangeKind::Added => summary.added += 1,
                GitNoteChangeKind::Modified => summary.modified += 1,
                GitNoteChangeKind::Deleted => summary.deleted += 1,
                GitNoteChangeKind::Unchanged => summary.unchanged += 1,
                GitNoteChangeKind::BecameEligible => summary.became_eligible += 1,
                GitNoteChangeKind::BecameIneligible => summary.became_ineligible += 1,
            }
        }
        summary
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// Compare the exact previously reviewed before/after wanted commits within
/// the same owner/repo/branch and origin (case-sensitive exact labels).
/// Each immutable input has already passed full selected tree validation;
/// unsafe trees cannot become partial reports. A same-path ineligible entry
/// is reported separately, not as added/deleted. Hidden/unsupported entries
/// that were never eligible are omitted. This is a read-only planning artifact.
pub fn compare_git_snapshots(
    before: &VerifiedPublicGitSnapshot,
    after: &VerifiedPublicGitSnapshot,
    reviewed_before: &str,
    reviewed_after: &str,
) -> io::Result<GitSnapshotComparison> {
    let before_source = before.source();
    let after_source = after.source();
    if before_source.owner() != after_source.owner()
        || before_source.repo() != after_source.repo()
        || before_source.branch() != after_source.branch()
        || before_source.origin() != after_source.origin()
    {
        return Err(invalid("Git snapshot source identity or origin mismatch"));
    }
    if before_source.commit_id() != reviewed_before
        || after_source.commit_id() != reviewed_after
        || before.snapshot().commit_id() != reviewed_before
        || after.snapshot().commit_id() != reviewed_after
    {
        return Err(invalid("Git snapshot reviewed commit changed"));
    }

    let before_tree = before.snapshot();
    let after_tree = after.snapshot();
    let old = before_tree.markdown();
    let new = after_tree.markdown();
    let capacity = old
        .len()
        .checked_add(new.len())
        .filter(|n| *n <= MAX_COMPARISON_PATHS)
        .ok_or_else(|| invalid("Git snapshot comparison count exceeds limit"))?;
    let mut changes = Vec::with_capacity(capacity);
    let mut path_bytes = 0usize;
    let mut old = old.iter().peekable();
    let mut new = new.iter().peekable();
    // Both input lists have canonical ascending path order from the tree
    // validator; no title matching, case folding, or untrusted path joins.
    while old.peek().is_some() || new.peek().is_some() {
        let order = match (old.peek(), new.peek()) {
            (Some(a), Some(b)) => a.path().cmp(b.path()),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => break,
        };
        let (a, b, kind): (
            Option<&MarkdownPath>,
            Option<&MarkdownPath>,
            GitNoteChangeKind,
        ) = match order {
            Ordering::Less => {
                let entry = old.next().expect("iterator has older path");
                let kind = if after_tree.is_excluded_markdown_path(entry.path()) {
                    GitNoteChangeKind::BecameIneligible
                } else {
                    GitNoteChangeKind::Deleted
                };
                (Some(entry), None, kind)
            }
            Ordering::Greater => {
                let entry = new.next().expect("iterator has newer path");
                let kind = if before_tree.is_excluded_markdown_path(entry.path()) {
                    GitNoteChangeKind::BecameEligible
                } else {
                    GitNoteChangeKind::Added
                };
                (None, Some(entry), kind)
            }
            Ordering::Equal => {
                let a = old.next().expect("iterator has older path");
                let b = new.next().expect("iterator has newer path");
                let kind = if a.object_id() == b.object_id() {
                    GitNoteChangeKind::Unchanged
                } else {
                    GitNoteChangeKind::Modified
                };
                (Some(a), Some(b), kind)
            }
        };
        let path = a.or(b).expect("comparison row has a path").path();
        path_bytes = path_bytes
            .checked_add(path.len())
            .filter(|n| *n <= MAX_COMPARISON_PATH_BYTES)
            .ok_or_else(|| invalid("Git snapshot comparison path bytes exceed limit"))?;
        changes.push(GitNoteChange {
            path: path.to_owned(),
            kind,
            before_blob_id: a.map(|entry| entry.object_id().to_owned()),
            after_blob_id: b.map(|entry| entry.object_id().to_owned()),
        });
    }

    Ok(GitSnapshotComparison {
        origin: before_source.origin(),
        owner: before_source.owner().to_owned(),
        repo: before_source.repo().to_owned(),
        branch: before_source.branch().to_owned(),
        before_commit: reviewed_before.to_owned(),
        after_commit: reviewed_after.to_owned(),
        before_skipped_count: before_tree.skipped_markdown_count(),
        after_skipped_count: after_tree.skipped_markdown_count(),
        changes,
    })
}
