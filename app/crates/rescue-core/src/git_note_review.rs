//! Explicit, one-shot review of a single Markdown blob in a verified Git
//! snapshot. No network, filesystem, automatic import, or provider evidence.
//! The caller must bind repository and branch labels to its actual selected
//! fetch request. Object verification alone does not attest their origin.
use crate::{
    git_fetch::{DecodedPack, PackObjectKind},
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

/// Bound source labels and SHA-1 object IDs, not a signature, remote freshness
/// guarantee, or verified provider observation. Do not interpret path as a
/// filesystem location; it is a reviewed Git-relative label only.
#[derive(PartialEq, Eq, Serialize)]
pub struct GitNoteSource {
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    root_tree_id: String,
    path: String,
    blob_id: String,
}
impl GitNoteSource {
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
pub struct GitNoteReview(ReviewedContent);

/// Consuming confirmation creates only an approved local artifact. No copy has
/// been stored or sent; a separate explicitly authorized import is required.
pub struct ApprovedGitNote(ReviewedContent);

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

impl GitNoteReview {
    pub fn prepare(pack: &DecodedPack, selection: GitNoteSelection<'_>) -> io::Result<Self> {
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
        let body = std::str::from_utf8(bytes)
            .map_err(|_| invalid("selected Git Markdown body is not UTF-8"))?;
        if body.trim_start_matches('\u{feff}').trim().is_empty()
            || body
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        {
            return Err(invalid("selected Git Markdown body is invalid"));
        }
        let source = GitNoteSource {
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
        let material = serde_json::to_vec(&("agent-rescue/git-note-review/v1", &source, body))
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
        let mut display = String::with_capacity(self.0.body.len());
        for c in self.0.body.chars() {
            if c == '\\' {
                display.push_str("\\\\");
            } else if c != '\n'
                && (c.is_control()
                    || matches!(c,
                '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
                '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' |
                '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}'))
            {
                write!(&mut display, "\\u{{{:x}}}", c as u32)
                    .expect("writing to String cannot fail");
            } else {
                display.push(c);
            }
        }
        display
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
        let fresh = Self::prepare(pack, current_selection)?;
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
