//! Pure, read-only comparison of three explicitly supplied note observations.
//!
//! This module neither discovers a Git merge base nor establishes provenance.
//! Callers must obtain complete observations of the same note from a verified
//! common ancestor, local state and remote state; an unavailable observation is
//! an error at the boundary, never an absent note. No file, repository or
//! network operations are performed, including after a successful review.

use crate::{RescueError, Result, memory_library};

/// Keep a single three-way request within 3 * 64 KiB of body data.
pub const MAX_RECONCILIATION_NOTE_BYTES: usize = memory_library::MAX_NOTE_BYTES;
const MAX_REVISION_BYTES: usize = 128;

/// Caller-supplied vault identity and exact case-sensitive Markdown path.
/// This is identity metadata, not a path to open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NoteIdentity<'a> {
    pub vault_id: &'a str,
    pub path: &'a str,
}

/// One complete observation, not a potentially missing download.
/// `content: None` represents a positively established absence; `Some(&[])`
/// represents an existing empty note. Revision IDs must identify an observation
/// or snapshot, not the note's title or its mutable branch name alone.
#[derive(Clone, Copy)]
pub struct NoteVersion<'a> {
    pub identity: NoteIdentity<'a>,
    pub revision: &'a str,
    pub content: Option<&'a [u8]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconciliationKind {
    Unchanged,
    LocalOnly(ChangeKind),
    RemoteOnly(ChangeKind),
    /// Both descendants have changed to exactly the same state.
    Converged(ChangeKind),
    /// Descendants disagree; no content is selected automatically.
    Conflict {
        local: ChangeKind,
        remote: ChangeKind,
    },
}

/// Ephemeral review result. The private binding detects stale inputs, not a
/// trusted commit, an authenticated repository or proof of human consent.
///
/// It contains no body bytes and deliberately offers no application method.
pub struct ReconciliationPlan {
    kind: ReconciliationKind,
    binding: blake3::Hash,
}

impl ReconciliationPlan {
    pub fn kind(&self) -> ReconciliationKind {
        self.kind
    }

    /// Revalidate all three freshly observed identities, revisions and exact
    /// bytes. A future writer must additionally enforce its own atomic revision
    /// guards and explicit approval; this check alone is not authorization.
    pub fn verify_current(
        &self,
        base: &NoteVersion<'_>,
        local: &NoteVersion<'_>,
        remote: &NoteVersion<'_>,
    ) -> Result<()> {
        let current = plan(base, local, remote)?;
        if current.binding != self.binding {
            return Err(RescueError::Invalid("stale note reconciliation review"));
        }
        Ok(())
    }
}

fn validate_observation(version: &NoteVersion<'_>) -> Result<()> {
    crate::validate_id(version.identity.vault_id)?;
    memory_library::validate_source_path(version.identity.path)?;
    if version.revision.is_empty()
        || version.revision.len() > MAX_REVISION_BYTES
        || !version
            .revision
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
    {
        return Err(RescueError::Invalid("note observation revision"));
    }
    if version
        .content
        .is_some_and(|bytes| bytes.len() > MAX_RECONCILIATION_NOTE_BYTES)
    {
        return Err(RescueError::Invalid("note reconciliation byte quota"));
    }
    Ok(())
}

fn change(base: Option<&[u8]>, observed: Option<&[u8]>) -> Option<ChangeKind> {
    if base == observed {
        return None;
    }
    match (base, observed) {
        (None, Some(_)) => Some(ChangeKind::Added),
        (Some(_), None) => Some(ChangeKind::Deleted),
        (Some(_), Some(_)) => Some(ChangeKind::Modified),
        (None, None) => None,
    }
}

fn bind_field(hasher: &mut blake3::Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

/// Compare bounded, exact byte slices without normalizing whitespace,
/// Unicode, line endings or BOMs. Binary/invalid-UTF8 content is compared as
/// bytes only; no Markdown validity or safe rendering is implied.
pub fn plan(
    base: &NoteVersion<'_>,
    local: &NoteVersion<'_>,
    remote: &NoteVersion<'_>,
) -> Result<ReconciliationPlan> {
    for version in [base, local, remote] {
        validate_observation(version)?;
        if version.identity != base.identity {
            return Err(RescueError::Invalid(
                "note reconciliation identity mismatch",
            ));
        }
    }
    let kind = match (
        change(base.content, local.content),
        change(base.content, remote.content),
    ) {
        (None, None) => ReconciliationKind::Unchanged,
        (Some(local), None) => ReconciliationKind::LocalOnly(local),
        (None, Some(remote)) => ReconciliationKind::RemoteOnly(remote),
        (Some(change), Some(_)) if local.content == remote.content => {
            ReconciliationKind::Converged(change)
        }
        (Some(local), Some(remote)) => ReconciliationKind::Conflict { local, remote },
    };

    let mut hasher = blake3::Hasher::new();
    hasher.update(b"agent-rescue/note-reconciliation/v1\0");
    bind_field(&mut hasher, base.identity.vault_id.as_bytes());
    bind_field(&mut hasher, base.identity.path.as_bytes());
    for version in [base, local, remote] {
        bind_field(&mut hasher, version.revision.as_bytes());
        if let Some(bytes) = version.content {
            hasher.update(&[1]);
            bind_field(&mut hasher, bytes);
        } else {
            hasher.update(&[0]);
        }
    }

    Ok(ReconciliationPlan {
        kind,
        binding: hasher.finalize(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> NoteIdentity<'static> {
        NoteIdentity {
            vault_id: "vault_1",
            path: "Plans/Note.md",
        }
    }

    fn inputs<'a>(
        base: Option<&'a [u8]>,
        local: Option<&'a [u8]>,
        remote: Option<&'a [u8]>,
    ) -> [NoteVersion<'a>; 3] {
        [
            NoteVersion {
                identity: identity(),
                revision: "base-1",
                content: base,
            },
            NoteVersion {
                identity: identity(),
                revision: "local-1",
                content: local,
            },
            NoteVersion {
                identity: identity(),
                revision: "remote-1",
                content: remote,
            },
        ]
    }

    fn inspect(
        base: Option<&[u8]>,
        local: Option<&[u8]>,
        remote: Option<&[u8]>,
    ) -> ReconciliationKind {
        let [b, l, r] = inputs(base, local, remote);
        plan(&b, &l, &r).unwrap().kind()
    }

    #[test]
    fn exhaustive_three_way_presence_and_equality() {
        use ChangeKind::*;
        use ReconciliationKind::*;
        let a = Some(b"A".as_slice());
        let b = Some(b"B".as_slice());
        let c = Some(b"C".as_slice());
        assert_eq!(inspect(a, a, a), Unchanged);
        assert_eq!(inspect(None, None, None), Unchanged);
        assert_eq!(inspect(a, b, a), LocalOnly(Modified));
        assert_eq!(inspect(a, a, b), RemoteOnly(Modified));
        assert_eq!(inspect(a, b, b), Converged(Modified));
        assert_eq!(
            inspect(a, b, c),
            Conflict {
                local: Modified,
                remote: Modified
            }
        );
        assert_eq!(inspect(a, None, a), LocalOnly(Deleted));
        assert_eq!(inspect(a, a, None), RemoteOnly(Deleted));
        assert_eq!(inspect(a, None, None), Converged(Deleted));
        assert_eq!(
            inspect(a, None, b),
            Conflict {
                local: Deleted,
                remote: Modified
            }
        );
        assert_eq!(
            inspect(a, b, None),
            Conflict {
                local: Modified,
                remote: Deleted
            }
        );
        assert_eq!(inspect(None, a, None), LocalOnly(Added));
        assert_eq!(inspect(None, None, a), RemoteOnly(Added));
        assert_eq!(inspect(None, a, a), Converged(Added));
        assert_eq!(
            inspect(None, a, b),
            Conflict {
                local: Added,
                remote: Added
            }
        );
    }

    #[test]
    fn compares_exact_bytes_and_empty_is_not_absence() {
        use ChangeKind::*;
        use ReconciliationKind::*;
        assert_eq!(inspect(Some(b""), None, Some(b"")), LocalOnly(Deleted));
        assert_eq!(inspect(None, Some(b""), None), LocalOnly(Added));
        assert_eq!(
            inspect(
                Some(b"# Note\n"),
                Some(b"# Note\r\n"),
                Some(b"\xef\xbb\xbf# Note\n")
            ),
            Conflict {
                local: Modified,
                remote: Modified
            }
        );
        assert_eq!(
            inspect(Some(b"\xff"), Some(b"\xfe"), Some(b"\xff")),
            LocalOnly(Modified)
        );
    }

    #[test]
    fn rejects_mismatched_vault_or_path_even_if_content_matches() {
        let [b, mut l, mut r] = inputs(Some(b"a"), Some(b"a"), Some(b"a"));
        l.identity.path = "Plans/note.md";
        assert!(plan(&b, &l, &r).is_err());
        l.identity = identity();
        r.identity.vault_id = "other";
        assert!(plan(&b, &l, &r).is_err());
    }

    #[test]
    fn rejects_invalid_identity_revision_and_excess_blob_size() {
        let [mut b, mut l, mut r] = inputs(None, None, None);
        for invalid in [
            "../Note.md",
            "/Note.md",
            "Folder//Note.md",
            "Folder/Note.txt",
            "Folder\\Note.md",
            "x\u{202e}.md",
        ] {
            let invalid_identity = NoteIdentity {
                path: invalid,
                ..identity()
            };
            b.identity = invalid_identity;
            l.identity = invalid_identity;
            r.identity = invalid_identity;
            assert!(plan(&b, &l, &r).is_err());
        }
        let bad_vault = NoteIdentity {
            vault_id: "../vault",
            ..identity()
        };
        b.identity = bad_vault;
        l.identity = bad_vault;
        r.identity = bad_vault;
        assert!(plan(&b, &l, &r).is_err());
        [b, l, r] = inputs(None, None, None);
        for invalid in ["", "r 1", "r\n1", "r/1"] {
            b.revision = invalid;
            assert!(plan(&b, &l, &r).is_err());
        }
        let long = "x".repeat(129);
        b.revision = &long;
        assert!(plan(&b, &l, &r).is_err());
        let too_large = vec![0; MAX_RECONCILIATION_NOTE_BYTES + 1];
        let [b, l, r] = inputs(Some(&too_large), None, None);
        assert!(plan(&b, &l, &r).is_err());
        let at_limit = vec![0; MAX_RECONCILIATION_NOTE_BYTES];
        let [b, l, r] = inputs(Some(&at_limit), None, None);
        assert!(plan(&b, &l, &r).is_ok());
    }

    #[test]
    fn stale_review_on_any_revision_body_presence_or_identity_change() {
        let [b, l, r] = inputs(Some(b"old"), Some(b"new"), Some(b"old"));
        let review = plan(&b, &l, &r).unwrap();
        assert!(review.verify_current(&b, &l, &r).is_ok());
        let mut new_base = b;
        new_base.revision = "base-2";
        assert!(review.verify_current(&new_base, &l, &r).is_err());
        let mut local = l;
        local.revision = "local-2";
        assert!(review.verify_current(&b, &local, &r).is_err());
        local = l;
        local.content = Some(b"newer");
        assert!(review.verify_current(&b, &local, &r).is_err());
        let mut remote = r;
        remote.revision = "remote-2";
        assert!(review.verify_current(&b, &l, &remote).is_err());
        remote = r;
        remote.content = None;
        assert!(review.verify_current(&b, &l, &remote).is_err());
        let [mut b, mut l, mut r] = [b, l, r];
        b.identity.path = "Other.md";
        l.identity.path = "Other.md";
        r.identity.path = "Other.md";
        assert!(review.verify_current(&b, &l, &r).is_err());
    }

    #[test]
    fn review_binds_presence_side_and_nul_bytes_without_ambiguity() {
        let [b, l, r] = inputs(None, Some(b""), Some(b""));
        let review = plan(&b, &l, &r).unwrap();
        let [b, l, r] = inputs(Some(b""), Some(b""), Some(b""));
        assert!(review.verify_current(&b, &l, &r).is_err());
        let [b, l, r] = inputs(None, Some(b"a\0b"), Some(b"ab"));
        let review = plan(&b, &l, &r).unwrap();
        let [b, l, r] = inputs(None, Some(b"ab"), Some(b"a\0b"));
        assert_eq!(review.kind(), plan(&b, &l, &r).unwrap().kind());
        assert!(review.verify_current(&b, &l, &r).is_err());
    }
}
