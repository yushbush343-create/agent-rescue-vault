//! Explicit, one-shot review of a single Markdown blob in a verified Git
//! snapshot. No network, filesystem, automatic import, or provider evidence.
//! Standalone object verification never attests repository/branch origin.
//! Only the public snapshot transport wrapper creates public fetch evidence.
use crate::{
    git_fetch::{DecodedPack, PackObjectKind},
    git_public_snapshot::GitSnapshotSource,
    git_remote::public_github_endpoint,
    git_tree::validate_wanted_tree,
    memory_library::{MAX_NOTE_BYTES, validate_source_path},
};
use serde::Serialize;
use std::{fmt::Write as _, io};

/// Exact values displayed in the selected public-repository snapshot UI.
/// The commit and blob must be present and path-qualified in the decoded pack.
#[derive(Clone, Copy)]
pub struct GitNoteSelection<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub branch: &'a str,
    pub commit_id: &'a str,
    pub path: &'a str,
    pub blob_id: &'a str,
}

/// Distinguishes user-labelled immutable local content from an anonymous
/// public GitHub depth-one fetch validated by the crate's transport boundary.
/// Neither is a signature, live freshness guarantee, or provider observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GitNoteOrigin {
    LocalSnapshot,
    PublicGitHubShallowFetch,
}

/// Bound source labels and SHA-1 object IDs, not a signature, remote freshness
/// guarantee, or verified provider observation. Do not interpret path as a
/// filesystem location; it is a reviewed Git-relative label only.
#[derive(PartialEq, Eq, Serialize)]
pub struct GitNoteSource {
    origin: GitNoteOrigin,
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    root_tree_id: String,
    path: String,
    blob_id: String,
}
impl GitNoteSource {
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
    pub fn root_tree_id(&self) -> &str {
        &self.root_tree_id
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn blob_id(&self) -> &str {
        &self.blob_id
    }
}

struct ReviewedContent {
    source: GitNoteSource,
    body: String,
    digest: String,
}

/// The caller must display source labels separately as trusted UI chrome and
/// every page of the untrusted body, using a plain text widget. Never execute
/// or automatically follow embedded links or instructions. No Debug/Serialize
/// implementation is provided for the sensitive reviewed body.
///
/// External callers cannot mark standalone packs as public transport evidence:
/// ```compile_fail
/// use rescue_core::{git_fetch::DecodedPack, git_note_review::{GitNoteReview, GitNoteSelection, GitNoteOrigin}};
/// fn forge(pack: &DecodedPack, selection: GitNoteSelection<'_>) {
///     let _ = GitNoteReview::prepare_with_origin(pack, selection, GitNoteOrigin::PublicGitHubShallowFetch);
/// }
/// ```
pub struct GitNoteReview(ReviewedContent);

/// Consuming confirmation creates only an approved local artifact. No copy has
/// been stored or sent; a separate explicitly authorized import is required.
pub struct ApprovedGitNote(ReviewedContent);

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub(crate) fn validate_note_body(bytes: &[u8]) -> io::Result<&str> {
    if bytes.is_empty() || bytes.len() > MAX_NOTE_BYTES {
        return Err(invalid("selected Git Markdown body exceeds allowed size"));
    }
    let body = std::str::from_utf8(bytes)
        .map_err(|_| invalid("selected Git Markdown body is not UTF-8"))?;
    if body.trim_start_matches('\u{feff}').trim().is_empty()
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err(invalid("selected Git Markdown body is invalid"));
    }
    Ok(body)
}

pub(crate) fn display_note_body(body: &str) -> String {
    let mut display = String::with_capacity(body.len());
    for c in body.chars() {
        if c == '\\' {
            display.push_str("\\\\");
        } else if c != '\n'
            && (c.is_control()
                || matches!(c,
                '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
                '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' |
                '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}'))
        {
            write!(&mut display, "\\u{{{:x}}}", c as u32).expect("writing to String cannot fail");
        } else {
            display.push(c);
        }
    }
    display
}

impl GitNoteReview {
    /// Construct a local snapshot review. Caller-provided repository labels
    /// are not verified remote origin, even for a valid Git pack.
    pub fn prepare(pack: &DecodedPack, selection: GitNoteSelection<'_>) -> io::Result<Self> {
        Self::prepare_with_origin(pack, selection, GitNoteOrigin::LocalSnapshot)
    }

    /// Internal binding requires a source whose private constructor is owned
    /// by the transport/snapshot module. No caller may pass a bare origin flag.
    pub(crate) fn prepare_bound(
        pack: &DecodedPack,
        source: &GitSnapshotSource,
        path: &str,
        blob_id: &str,
    ) -> io::Result<Self> {
        Self::prepare_with_origin(
            pack,
            GitNoteSelection {
                owner: source.owner(),
                repo: source.repo(),
                branch: source.branch(),
                commit_id: source.commit_id(),
                path,
                blob_id,
            },
            source.origin(),
        )
    }

    fn prepare_with_origin(
        pack: &DecodedPack,
        selection: GitNoteSelection<'_>,
        origin: GitNoteOrigin,
    ) -> io::Result<Self> {
        public_github_endpoint(selection.owner, selection.repo)?;
        if selection.branch.is_empty()
            || selection.branch.len() > 245
            || !selection.branch.is_ascii()
            || selection.branch.chars().any(char::is_control)
            || gix_validate::reference::name(
                format!("refs/heads/{}", selection.branch).as_bytes().into(),
            )
            .is_err()
        {
            return Err(invalid("invalid reviewed Git branch"));
        }
        validate_source_path(selection.path)
            .map_err(|_| invalid("invalid reviewed Git Markdown path"))?;
        if selection.commit_id != pack.wanted_commit() {
            return Err(invalid("reviewed Git commit does not match decoded pack"));
        }
        // Independently regenerate the graph candidate list from immutable
        // content-addressed objects rather than trusting a caller-built list.
        let snapshot = validate_wanted_tree(pack)?;
        let candidate = snapshot
            .markdown()
            .binary_search_by(|entry| entry.path().cmp(selection.path))
            .ok()
            .map(|index| &snapshot.markdown()[index])
            .filter(|entry| entry.object_id() == selection.blob_id)
            .ok_or_else(|| {
                invalid("selected Git Markdown path/blob is not in verified snapshot")
            })?;
        let object = pack
            .get(selection.blob_id)
            .filter(|object| object.kind() == PackObjectKind::Blob)
            .ok_or_else(|| invalid("selected Git Markdown blob missing"))?;
        let bytes = object.as_bytes();
        if bytes.len() != candidate.byte_count() || bytes.is_empty() || bytes.len() > MAX_NOTE_BYTES
        {
            return Err(invalid(
                "selected Git Markdown body size does not match candidate",
            ));
        }
        let body = validate_note_body(bytes)?;
        let source = GitNoteSource {
            origin,
            owner: selection.owner.to_owned(),
            repo: selection.repo.to_owned(),
            branch: selection.branch.to_owned(),
            commit_id: snapshot.commit_id().to_owned(),
            root_tree_id: snapshot.root_tree_id().to_owned(),
            path: candidate.path().to_owned(),
            blob_id: candidate.object_id().to_owned(),
        };
        // Serialize a version-tagged tuple to frame every field unambiguously.
        // BLAKE3 is an equality binding for this review, not authentication.
        let material = serde_json::to_vec(&("agent-rescue/git-note-review/v2", &source, body))
            .map_err(|_| invalid("could not encode reviewed Git note"))?;
        let digest = blake3::hash(&material).to_hex().to_string();
        Ok(Self(ReviewedContent {
            source,
            body: body.to_owned(),
            digest,
        }))
    }

    pub fn source(&self) -> &GitNoteSource {
        &self.0.source
    }
    pub fn body(&self) -> &str {
        &self.0.body
    }
    pub fn digest(&self) -> &str {
        &self.0.digest
    }
    pub fn byte_count(&self) -> usize {
        self.0.body.len()
    }

    /// Reversible plain-text representation for review, preserving line feeds
    /// while doubling literal backslashes and escaping controls/invisible bidi
    /// characters as \u{hex}. Keep the raw body unchanged in the digest and
    /// any approved artifact. Paginate this entire view without truncation.
    pub fn display_body(&self) -> String {
        display_note_body(&self.0.body)
    }

    /// Consume the ephemeral review and revalidate against the current,
    /// immutable decoded pack and exact current selection. If either source or
    /// bytes differ, require a new review. Pass a separately retained digest
    /// only after the person approved this complete preview.
    pub fn confirm(
        self,
        pack: &DecodedPack,
        current_selection: GitNoteSelection<'_>,
        approved_digest: &str,
    ) -> io::Result<ApprovedGitNote> {
        if self.digest() != approved_digest {
            return Err(invalid("Git note approval does not match reviewed digest"));
        }
        let fresh = Self::prepare_with_origin(pack, current_selection, self.0.source.origin)?;
        if self.0.source != fresh.0.source
            || self.0.body != fresh.0.body
            || self.0.digest != fresh.0.digest
        {
            return Err(invalid("Git note selection changed; review again"));
        }
        Ok(ApprovedGitNote(fresh.0))
    }
}

impl ApprovedGitNote {
    pub fn source(&self) -> &GitNoteSource {
        &self.0.source
    }
    pub fn body(&self) -> &str {
        &self.0.body
    }
    pub fn digest(&self) -> &str {
        &self.0.digest
    }
    pub fn byte_count(&self) -> usize {
        self.0.body.len()
    }
}

#[cfg(test)]
mod origin_tests {
    use super::*;
    use crate::git_fetch::{
        decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    };

    #[test]
    fn review_digest_binds_origin_and_confirmation_preserves_it() {
        let ad = include_bytes!("../tests/fixtures/upload-pack/shallow-advertisement.bin");
        let raw = include_bytes!("../tests/fixtures/upload-pack/shallow-response.bin");
        let request = prepare_shallow_branch_fetch(ad, "main").unwrap();
        let pack =
            decode_fetch_pack(&request, &verify_fetch_envelope(&request, raw).unwrap()).unwrap();
        let selection = GitNoteSelection {
            owner: "fixture-owner",
            repo: "fixture-repo",
            branch: "main",
            commit_id: pack.wanted_commit(),
            path: "Note.md",
            blob_id: "f1613c438267cc9e34d1b3f0b232e090ceb749f0",
        };
        let local = GitNoteReview::prepare(&pack, selection).unwrap();
        // Internal unit-only synthetic origin tests digest separation. It is
        // not evidence of a real network request and no such origin constructor
        // is exposed to callers outside the crate.
        let marked = GitNoteReview::prepare_with_origin(
            &pack,
            selection,
            GitNoteOrigin::PublicGitHubShallowFetch,
        )
        .unwrap();
        assert_eq!(local.body(), marked.body());
        assert_ne!(local.digest(), marked.digest());
        let digest = marked.digest().to_owned();
        let approved = marked.confirm(&pack, selection, &digest).unwrap();
        assert_eq!(
            approved.source().origin(),
            GitNoteOrigin::PublicGitHubShallowFetch
        );
        assert_eq!(approved.digest(), digest);
        // Exercise persistence with the sealed synthetic reviewed artifact.
        // This fixture is not proof of a live remote fetch.
        let dir = tempfile::tempdir().unwrap();
        let library = crate::memory_library::MemoryLibrary::new(dir.path());
        let remote_id = library.import_approved_git_note(approved).unwrap().0;
        let local_digest = local.digest().to_owned();
        let local_approved = local.confirm(&pack, selection, &local_digest).unwrap();
        let local_id = library.import_approved_git_note(local_approved).unwrap().0;
        assert_ne!(remote_id, local_id);
        let reopened = crate::memory_library::MemoryLibrary::new(dir.path());
        assert_eq!(
            reopened
                .get(remote_id)
                .unwrap()
                .git_source()
                .unwrap()
                .origin(),
            GitNoteOrigin::PublicGitHubShallowFetch
        );
        assert_eq!(
            reopened
                .get(local_id)
                .unwrap()
                .git_source()
                .unwrap()
                .origin(),
            GitNoteOrigin::LocalSnapshot
        );
    }
}
