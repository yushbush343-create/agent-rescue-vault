//! Local, one-shot review of a single private copy's exact Markdown body.
//! This is a new user-selected copy, never an edit to the original source.
//! No source access, destination selection, transmission, or file writing.
//! Platform code needs separate explicit authorization to write or share bytes.
use crate::{
    RescueError, Result,
    memory_library::{ContextLibraryIdentity, LibraryNote, MAX_NOTE_BYTES, MemoryLibrary},
};
use std::fmt::Write as _;

/// Ephemeral export preview. Display the note ID in separate UI chrome and
/// every page of the safe plain-text representation; warn that the raw note
/// may contain private information. No destination or transfer permission.
pub struct PrivateNoteExportReview {
    identity: ContextLibraryIdentity,
    note: LibraryNote,
    digest: String,
}

/// Exact note body approved for local export preparation. Nothing is written.
/// A platform picker or explicit destination confirmation is still required.
pub struct ApprovedPrivateNoteExport {
    note_id: u64,
    body: String,
    digest: String,
}

pub fn review_private_note_export(
    library: &MemoryLibrary,
    note_id: u64,
) -> Result<PrivateNoteExportReview> {
    let (identity, note) = library.private_note_snapshot(note_id)?;
    if note.body.len() > MAX_NOTE_BYTES {
        return Err(RescueError::Invalid("note exceeds export byte limit"));
    }
    // Bind all private note state (not just body) to the review. Only the
    // opaque digest is retained; none of these metadata are exported.
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"agent-rescue/private-note-export/v1\0");
    hasher.update(&serde_json::to_vec(&note)?);
    let digest = hasher.finalize().to_hex().to_string();
    Ok(PrivateNoteExportReview {
        identity,
        note,
        digest,
    })
}

impl PrivateNoteExportReview {
    pub fn note_id(&self) -> u64 {
        self.note.id
    }
    /// Safe generic filename suggestion, never the original source label,
    /// title, provider path, or destination. The picker remains authoritative
    /// and the user can choose another name.
    pub fn suggested_filename(&self) -> String {
        copy_filename(self.note.id)
    }
    pub fn body(&self) -> &str {
        &self.note.body
    }
    pub fn byte_count(&self) -> usize {
        self.note.body.len()
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// Reversible plain-text representation: display controls/invisible marks
    /// as \u{hex}, double literal backslashes, preserve line feeds. Export
    /// uses the exact original body, never this display representation.
    pub fn display_body(&self) -> String {
        let mut display = String::with_capacity(self.note.body.len());
        for c in self.note.body.chars() {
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

    /// Consume the review only after explicit approval; confirm identity,
    /// exact note state, and digest against a fresh locked library read.
    /// The approved body is a point-in-time artifact, not a repeatable grant.
    pub fn confirm(
        self,
        library: &MemoryLibrary,
        current_note_id: u64,
        approved_digest: &str,
    ) -> Result<ApprovedPrivateNoteExport> {
        if self.note.id != current_note_id || self.digest != approved_digest {
            return Err(RescueError::Invalid(
                "note export does not match reviewed selection",
            ));
        }
        let fresh = review_private_note_export(library, current_note_id)?;
        if self.identity != fresh.identity || self.note != fresh.note || self.digest != fresh.digest
        {
            return Err(RescueError::Invalid(
                "private note changed; review export again",
            ));
        }
        Ok(ApprovedPrivateNoteExport {
            note_id: fresh.note.id,
            body: fresh.note.body,
            digest: fresh.digest,
        })
    }
}
impl ApprovedPrivateNoteExport {
    pub fn note_id(&self) -> u64 {
        self.note_id
    }
    /// Same generic user-copy filename suggestion as the preview; no original
    /// source document is opened or modified by this artifact.
    pub fn suggested_filename(&self) -> String {
        copy_filename(self.note_id)
    }
    pub fn body(&self) -> &str {
        &self.body
    }
    pub fn byte_count(&self) -> usize {
        self.body.len()
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

fn copy_filename(note_id: u64) -> String {
    format!("note-{note_id}.md")
}
