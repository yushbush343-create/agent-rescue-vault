//! Independent app-private provenance and receipt trust-boundary tests.
use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_library::MemoryLibrary,
};
use std::{fs, path::Path};

fn provider_note(lib: &MemoryLibrary, bytes: &[u8], source: &str) -> u64 {
    let reviewed = lib
        .prepare_provider_import(
            "com.example.documents",
            "root:private",
            "doc:note",
            source,
            bytes,
        )
        .unwrap();
    lib.commit_provider_import(reviewed).unwrap().0
}

#[test]
fn grafting_real_provider_evidence_onto_manual_same_content_copy_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let body = b"# Same body";
    let manual = lib.import_at_path(body, Some("Same.md")).unwrap().0;
    let verified = provider_note(&lib, body, "Same.md");
    assert_ne!(manual, verified);
    let file = dir.path().join(".memory-library.json");
    let original = fs::read(&file).unwrap();
    let mut forged: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let evidence = forged["notes"][1]["provider_evidence"].clone();
    forged["notes"][0]["provider_evidence"] = evidence;
    let modified = serde_json::to_vec(&forged).unwrap();
    fs::write(&file, &modified).unwrap();
    assert!(lib.list().is_err());
    assert_eq!(fs::read(&file).unwrap(), modified);
    fs::write(&file, original).unwrap();
    assert!(!lib.get(manual).unwrap().provider_verified());
    assert!(lib.get(verified).unwrap().provider_verified());
}

#[test]
fn copied_provider_snapshot_cannot_be_verified_in_other_private_root() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let first_lib = MemoryLibrary::new(first.path());
    let second_lib = MemoryLibrary::new(second.path());
    provider_note(&first_lib, b"# first", "Note.md");
    let second_id = provider_note(&second_lib, b"# second", "Note.md");
    let second_file = second.path().join(".memory-library.json");
    let original = fs::read(&second_file).unwrap();
    fs::copy(first.path().join(".memory-library.json"), &second_file).unwrap();
    assert!(second_lib.list().is_err());
    assert!(
        second_lib
            .prepare_provider_import(
                "com.example.documents",
                "root:private",
                "doc:note",
                "Note.md",
                b"# another"
            )
            .is_err()
    );
    fs::write(second_file, original).unwrap();
    assert_eq!(second_lib.get(second_id).unwrap().body, "# second");
}

fn context_fixture(root: &Path) -> (Project, MemoryLibrary, u64) {
    let mut project = Project::new("project", "Private project").unwrap();
    project.add_task("task", "Task").unwrap();
    project
        .register_agent("agent", "Agent", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    project.assign("task", "agent").unwrap();
    let project = DatabaseStore::new(root).save(&project, None).unwrap();
    let library = MemoryLibrary::new(root);
    let note = library
        .import_at_path(b"# Same note", Some("Note.md"))
        .unwrap()
        .0;
    library
        .set_project_link(note, project.id(), false, true)
        .unwrap();
    (project, library, note)
}

#[test]
fn preparation_receipt_from_deleted_note_is_not_authority_for_reimported_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (project, lib, selected) = context_fixture(dir.path());
    let receipt_store = ContextReceiptStore::new(dir.path());
    let preview = ContextPreview::prepare(&project, &lib, "task", "agent", &[selected]).unwrap();
    let (_, original) = receipt_store
        .confirm_and_record(&preview, preview.digest())
        .unwrap();
    lib.remove(selected).unwrap();
    let replacement = lib
        .import_at_path(b"# Same note", Some("Note.md"))
        .unwrap()
        .0;
    assert_ne!(replacement, selected);
    lib.set_project_link(replacement, project.id(), false, true)
        .unwrap();
    assert!(
        receipt_store
            .confirm_and_record(&preview, preview.digest())
            .is_err()
    );
    let new_preview =
        ContextPreview::prepare(&project, &lib, "task", "agent", &[replacement]).unwrap();
    let (_, new_receipt) = receipt_store
        .confirm_and_record(&new_preview, new_preview.digest())
        .unwrap();
    assert_ne!(new_receipt.digest(), original.digest());
    assert_eq!(new_receipt.sequence(), original.sequence() + 1);
    let history = receipt_store.list_for_task("project", "task").unwrap();
    assert_eq!(history[1].note_ids(), &[selected]);
    assert_eq!(history[0].note_ids(), &[replacement]);
}
