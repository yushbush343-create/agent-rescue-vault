use rescue_core::{
    memory_library::MemoryLibrary,
    memory_reconciliation::{PrivateObservation, PrivateReconciliationReview},
    note_reconciliation::{ChangeKind, ReconciliationKind},
};
fn note(lib: &MemoryLibrary, body: &[u8], path: &str) -> u64 {
    let id = lib.import_at_path(body, Some(path)).unwrap().0;
    lib.set_project_link(id, "proj", false, true).unwrap();
    id
}
#[test]
fn linked_exact_path_copies_classify_changes_without_writes() {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let base = note(&lib, b"base\n", "Plans/Note.md");
    let local = note(&lib, b"local\n", "Plans/Note.md");
    let remote = note(&lib, b"remote\n", "Plans/Note.md");
    let observations = [
        PrivateObservation::Copy(base),
        PrivateObservation::Copy(local),
        PrivateObservation::Copy(remote),
    ];
    let before = std::fs::read(dir.path().join(".memory-library.json")).unwrap();
    let review = PrivateReconciliationReview::prepare(
        &lib,
        "proj",
        "user_vault_label",
        "Plans/Note.md",
        observations,
    )
    .unwrap();
    assert!(matches!(
        review.kind(),
        ReconciliationKind::Conflict {
            local: ChangeKind::Modified,
            remote: ChangeKind::Modified
        }
    ));
    review.verify_current(&lib).unwrap();
    assert_eq!(
        before,
        std::fs::read(dir.path().join(".memory-library.json")).unwrap()
    );
    lib.set_project_link(remote, "proj", true, false).unwrap();
    assert!(review.verify_current(&lib).is_err());
}
#[test]
fn known_absence_is_explicit_and_different_path_or_root_rejected() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(a.path());
    let other = MemoryLibrary::new(b.path());
    let one = note(&lib, b"x", "Note.md");
    let wrong = note(&lib, b"x", "Other.md");
    let same = note(&other, b"x", "Note.md");
    assert_eq!(same, one);
    let abs = PrivateObservation::KnownAbsent("explicit-baseline".into());
    let review = PrivateReconciliationReview::prepare(
        &lib,
        "proj",
        "vault",
        "Note.md",
        [abs.clone(), PrivateObservation::Copy(one), abs.clone()],
    )
    .unwrap();
    assert_eq!(
        review.kind(),
        ReconciliationKind::LocalOnly(ChangeKind::Added)
    );
    assert!(review.verify_current(&other).is_err());
    assert!(
        PrivateReconciliationReview::prepare(
            &lib,
            "proj",
            "vault",
            "Note.md",
            [abs.clone(), PrivateObservation::Copy(wrong), abs.clone()]
        )
        .is_err()
    );
    assert!(
        PrivateReconciliationReview::prepare(
            &lib,
            "proj",
            "vault",
            "Note.md",
            [abs.clone(), PrivateObservation::Copy(999), abs]
        )
        .is_err()
    );
}
