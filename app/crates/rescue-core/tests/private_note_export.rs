use rescue_core::{memory_library::MemoryLibrary, memory_note_export::review_private_note_export};
use std::fs;
#[test]
fn exact_review_and_confirmation_produces_body_only_without_writing_destination() {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let body = "# Private note\nUntrusted \u{202e} text\\ literal\r\n";
    let id = lib
        .import_at_path(body.as_bytes(), Some("Private/Note.md"))
        .unwrap()
        .0;
    lib.set_project_link(id, "private-project", false, true)
        .unwrap();
    let initial = fs::read(dir.path().join(".memory-library.json")).unwrap();
    let preview = review_private_note_export(&lib, id).unwrap();
    assert_eq!(preview.body(), body);
    assert_eq!(preview.byte_count(), body.len());
    assert_eq!(preview.note_id(), id);
    assert!(!preview.display_body().contains('\u{202e}'));
    assert!(preview.display_body().contains("\\u{202e}"));
    let digest = preview.digest().to_owned();
    let approved = preview.confirm(&lib, id, &digest).unwrap();
    assert_eq!(approved.body(), body);
    assert_eq!(approved.note_id(), id);
    assert_eq!(approved.digest(), digest);
    assert!(!approved.body().contains("Private/Note.md"));
    assert!(!approved.body().contains("private-project"));
    assert_eq!(
        fs::read(dir.path().join(".memory-library.json")).unwrap(),
        initial
    );
    assert!(!dir.path().join("Private").exists());
}

#[test]
fn review_rejects_cross_library_identical_note_changed_note_link_removal_and_wrong_digest() {
    let dir = tempfile::tempdir().unwrap();
    let other_dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let other = MemoryLibrary::new(other_dir.path());
    let id = lib.import(b"same body").unwrap().0;
    let other_id = other.import(b"same body").unwrap().0;
    assert_eq!(id, other_id);
    let preview = review_private_note_export(&lib, id).unwrap();
    let digest = preview.digest().to_owned();
    assert!(preview.confirm(&other, id, &digest).is_err());
    let preview = review_private_note_export(&lib, id).unwrap();
    assert!(preview.confirm(&lib, id, "wrong").is_err());
    let preview = review_private_note_export(&lib, id).unwrap();
    let digest = preview.digest().to_owned();
    assert!(preview.confirm(&lib, id + 1, &digest).is_err());
    let preview = review_private_note_export(&lib, id).unwrap();
    let digest = preview.digest().to_owned();
    lib.set_project_link(id, "project", false, true).unwrap();
    assert!(preview.confirm(&lib, id, &digest).is_err());
    let preview = review_private_note_export(&lib, id).unwrap();
    let digest = preview.digest().to_owned();
    lib.remove(id).unwrap();
    assert!(preview.confirm(&lib, id, &digest).is_err());
}

#[test]
fn export_preview_honors_body_byte_limit_and_missing_notes() {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let body = vec![b'x'; rescue_core::memory_library::MAX_NOTE_BYTES];
    let id = lib.import(&body).unwrap().0;
    let preview = review_private_note_export(&lib, id).unwrap();
    assert_eq!(preview.byte_count(), body.len());
    let digest = preview.digest().to_owned();
    assert_eq!(
        preview
            .confirm(&lib, id, &digest)
            .unwrap()
            .body()
            .as_bytes(),
        body
    );
    assert!(review_private_note_export(&lib, 999).is_err());
}

#[test]
fn suggested_filename_is_generic_safe_and_stable_not_original_source_path_or_title() {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let id = lib
        .import_at_path(
            b"# Title with / and .. and sensitive data",
            Some("Private/Original file.md"),
        )
        .unwrap()
        .0;
    let preview = review_private_note_export(&lib, id).unwrap();
    assert_eq!(preview.suggested_filename(), format!("note-{id}.md"));
    let digest = preview.digest().to_owned();
    let approved = preview.confirm(&lib, id, &digest).unwrap();
    assert_eq!(approved.suggested_filename(), format!("note-{id}.md"));
    assert_eq!(approved.body(), "# Title with / and .. and sensitive data");
}

#[cfg(unix)]
#[test]
fn same_path_replaced_library_directory_cannot_reuse_old_review() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("library");
    let previous = parent.path().join("previous");
    fs::create_dir(&root).unwrap();
    let lib = MemoryLibrary::new(&root);
    let id = lib.import(b"same exact note").unwrap().0;
    let preview = review_private_note_export(&lib, id).unwrap();
    let digest = preview.digest().to_owned();
    fs::rename(&root, &previous).unwrap();
    fs::create_dir(&root).unwrap();
    fs::copy(
        previous.join(".memory-library.json"),
        root.join(".memory-library.json"),
    )
    .unwrap();
    assert_eq!(lib.get(id).unwrap().body, "same exact note");
    assert!(preview.confirm(&lib, id, &digest).is_err());
}
