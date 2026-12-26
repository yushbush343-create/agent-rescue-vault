//! Final cross-feature tests of exact private copies, review freshness and provenance.
use rescue_core::{
    memory_library::MemoryLibrary,
    memory_note_export::review_private_note_export,
    memory_reconciliation::{PrivateObservation, PrivateReconciliationReview},
    note_reconciliation::ReconciliationKind,
};
use std::fs;

const PATH: &str = "Private/Review.md";
const PROJECT: &str = "project";
const BODY: &str =
    "\u{feff}# UTF-8 café e\u{301} 🐈\r\nPRIVATE_CANARY_39383\t\\u{202e} literal\u{202e}";

fn provider_note(lib: &MemoryLibrary, body: &[u8]) -> u64 {
    // Trusted platform callback fixture, not actual Android provider evidence.
    let review = lib
        .prepare_provider_import("fixture.docs", "opaque-root", "opaque-document", PATH, body)
        .unwrap();
    lib.commit_provider_import(review).unwrap().0
}

#[test]
fn provider_copy_export_preserves_exact_bom_combining_non_bmp_crlf_and_final_line_bytes() {
    let source = tempfile::tempdir().unwrap();
    let source_file = source.path().join("source.md");
    fs::write(&source_file, BODY.as_bytes()).unwrap();
    let private = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(private.path());
    let id = provider_note(&lib, &fs::read(&source_file).unwrap());
    lib.set_project_link(id, PROJECT, false, true).unwrap();
    assert!(lib.get(id).unwrap().provider_verified());
    let snapshot = private.path().join(".memory-library.json");
    let before = fs::read(&snapshot).unwrap();
    let preview = review_private_note_export(&lib, id).unwrap();
    let display = preview.display_body();
    assert!(!display.contains('\u{feff}'));
    assert!(!display.contains('\u{202e}'));
    assert!(display.contains("\\u{feff}"));
    assert!(display.contains("\\u{202e}"));
    assert!(display.contains("\\\\u{202e}"));
    assert_eq!(preview.byte_count(), BODY.len());
    let digest = preview.digest().to_owned();
    let approved = preview.confirm(&lib, id, &digest).unwrap();
    assert_eq!(approved.note_id(), id);
    assert_eq!(approved.digest(), digest);
    assert_eq!(approved.body().as_bytes(), BODY.as_bytes());
    assert!(!approved.body().ends_with('\n'));
    for meta in [
        PATH,
        PROJECT,
        "opaque-root",
        "opaque-document",
        "fixture.docs",
    ] {
        assert!(!approved.body().contains(meta));
    }
    // Review and approval are preparation only: no destination/source writes.
    assert_eq!(fs::read(&source_file).unwrap(), BODY.as_bytes());
    assert_eq!(fs::read(&snapshot).unwrap(), before);
    assert!(!private.path().join("Private").exists());
}

#[test]
fn evidence_downgrade_same_body_and_id_invalidates_pending_export_and_reconciliation() {
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let verified = provider_note(&lib, BODY.as_bytes());
    let manual = lib.import_at_path(BODY.as_bytes(), Some(PATH)).unwrap().0;
    assert_ne!(verified, manual);
    for id in [verified, manual] {
        lib.set_project_link(id, PROJECT, false, true).unwrap();
    }
    let export = review_private_note_export(&lib, verified).unwrap();
    let digest = export.digest().to_owned();
    let review = PrivateReconciliationReview::prepare(
        &lib,
        PROJECT,
        "supplied-vault-label",
        PATH,
        [
            PrivateObservation::Copy(manual),
            PrivateObservation::Copy(verified),
            PrivateObservation::Copy(manual),
        ],
    )
    .unwrap();
    assert_eq!(review.kind(), ReconciliationKind::Unchanged);
    assert!(review.verify_current(&lib).is_ok());
    // Legacy compatibility permits dropping evidence and treating this copy as
    // manual, but an existing exact-state review must no longer apply.
    let file = root.path().join(".memory-library.json");
    let mut snapshot: serde_json::Value =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    snapshot["notes"][0]
        .as_object_mut()
        .unwrap()
        .remove("provider_evidence");
    let downgraded = serde_json::to_vec(&snapshot).unwrap();
    fs::write(&file, &downgraded).unwrap();
    let current = lib.get(verified).unwrap();
    assert!(!current.provider_verified());
    assert_eq!(current.body, BODY);
    assert_eq!(current.source_path.as_deref(), Some(PATH));
    assert_eq!(current.project_ids, [PROJECT]);
    assert!(export.confirm(&lib, verified, &digest).is_err());
    assert!(review.verify_current(&lib).is_err());
    assert_eq!(fs::read(&file).unwrap(), downgraded);
    // A fresh review explicitly over the now-manual copy is valid and has a
    // different digest despite identical body bytes.
    let fresh = review_private_note_export(&lib, verified).unwrap();
    assert_ne!(fresh.digest(), digest);
    let current_digest = fresh.digest().to_owned();
    let approved = fresh.confirm(&lib, verified, &current_digest).unwrap();
    assert_eq!(approved.body().as_bytes(), BODY.as_bytes());
}

#[test]
fn stale_project_association_of_a_selected_provider_copy_invalidates_review_without_private_error_details()
 {
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let id = provider_note(&lib, BODY.as_bytes());
    lib.set_project_link(id, PROJECT, false, true).unwrap();
    let preview = review_private_note_export(&lib, id).unwrap();
    let digest = preview.digest().to_owned();
    let review = PrivateReconciliationReview::prepare(
        &lib,
        PROJECT,
        "supplied-label",
        PATH,
        [
            PrivateObservation::KnownAbsent("checked-1".into()),
            PrivateObservation::Copy(id),
            PrivateObservation::KnownAbsent("checked-2".into()),
        ],
    )
    .unwrap();
    lib.set_project_link(id, PROJECT, true, false).unwrap();
    let err = preview
        .confirm(&lib, id, &digest)
        .err()
        .expect("stale export refused")
        .to_string();
    let err2 = review
        .verify_current(&lib)
        .expect_err("stale reconciliation refused")
        .to_string();
    for error in [err, err2] {
        for secret in [
            "PRIVATE_CANARY_39383",
            PATH,
            "opaque-root",
            "opaque-document",
            "fixture.docs",
            &digest,
        ] {
            assert!(!error.contains(secret));
        }
    }
    assert_eq!(lib.get(id).unwrap().body, BODY);
}
