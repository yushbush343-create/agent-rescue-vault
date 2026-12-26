//! Independent QA26 boundary tests for the next authenticated workflow.
//! No real credentials, remote networking, filesystem checkout or sync.
use rescue_core::{
    git_remote::public_github_endpoint,
    memory_library::MemoryLibrary,
    memory_note_export::review_private_note_export,
    memory_reconciliation::{PrivateObservation, PrivateReconciliationReview},
    note_reconciliation::ReconciliationKind,
};
use std::fs;

const BODY: &[u8] = b"# Private review body CANARY\r\nunchanged bytes";
const PATH: &str = "Plans/PrivateCANARY.md";

fn fixture(lib: &MemoryLibrary) -> u64 {
    let note = lib.import_at_path(BODY, Some(PATH)).unwrap().0;
    lib.set_project_link(note, "p", false, true).unwrap();
    note
}

#[cfg(unix)]
#[test]
fn exact_export_and_three_way_review_are_not_transferable_to_recreated_same_path_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("private");
    fs::create_dir(&root).unwrap();
    let original_library = MemoryLibrary::new(&root);
    let original_note = fixture(&original_library);
    let export = review_private_note_export(&original_library, original_note).unwrap();
    assert_eq!(
        export.suggested_filename(),
        format!("note-{original_note}.md")
    );
    let digest = export.digest().to_owned();
    let merge_review = PrivateReconciliationReview::prepare(
        &original_library,
        "p",
        "supplied-vault",
        PATH,
        [
            PrivateObservation::Copy(original_note),
            PrivateObservation::Copy(original_note),
            PrivateObservation::Copy(original_note),
        ],
    )
    .unwrap();
    assert_eq!(merge_review.kind(), ReconciliationKind::Unchanged);
    // Preserve original inode and all bytes; create other root with identical
    // path, note IDs, metadata, content and approval digest. The identity of
    // the app-private directory—not merely its absolute path—must differ.
    let original_root = dir.path().join("previous-private");
    fs::rename(&root, &original_root).unwrap();
    fs::create_dir(&root).unwrap();
    let replacement = MemoryLibrary::new(&root);
    let replacement_note = fixture(&replacement);
    assert_eq!(replacement_note, original_note);
    let new_export = review_private_note_export(&replacement, replacement_note).unwrap();
    assert_eq!(new_export.digest(), digest);
    let result = export.confirm(&replacement, replacement_note, &digest);
    assert!(result.is_err());
    assert!(merge_review.verify_current(&replacement).is_err());
    assert_eq!(
        replacement.get(replacement_note).unwrap().body.as_bytes(),
        BODY
    );
    assert_eq!(
        MemoryLibrary::new(&original_root)
            .get(original_note)
            .unwrap()
            .body
            .as_bytes(),
        BODY
    );
}

#[test]
fn reviewed_provider_copy_delete_reimport_cannot_reuse_previous_export_or_reconciliation() {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    // Opaque mock provider identifiers, no actual Android provider or grant.
    let import = || {
        let review = lib
            .prepare_provider_import("fixture.test", "root:opaque", "doc:opaque", PATH, BODY)
            .unwrap();
        let note = lib.commit_provider_import(review).unwrap().0;
        lib.set_project_link(note, "p", false, true).unwrap();
        note
    };
    let old = import();
    let review = review_private_note_export(&lib, old).unwrap();
    let digest = review.digest().to_owned();
    let reconciliation = PrivateReconciliationReview::prepare(
        &lib,
        "p",
        "supplied-vault",
        PATH,
        [
            PrivateObservation::Copy(old),
            PrivateObservation::Copy(old),
            PrivateObservation::Copy(old),
        ],
    )
    .unwrap();
    lib.remove(old).unwrap();
    let new = import();
    assert_ne!(old, new);
    assert!(lib.get(new).unwrap().provider_verified());
    assert!(review.confirm(&lib, new, &digest).is_err());
    assert!(reconciliation.verify_current(&lib).is_err());
    let fresh = review_private_note_export(&lib, new).unwrap();
    assert_ne!(fresh.digest(), digest);
    assert_eq!(fresh.suggested_filename(), format!("note-{new}.md"));
    let approved_digest = fresh.digest().to_owned();
    let approved = fresh.confirm(&lib, new, &approved_digest).unwrap();
    assert_eq!(approved.body().as_bytes(), BODY);
    // Suggested destination never reveals original path/title or provider ID.
    assert!(!format!("note-{new}.md").contains("PrivateCANARY"));
}

#[test]
fn public_transport_target_never_accepts_credential_or_query_encoded_url_components() {
    let bad = [
        "user:mock-secret",
        "user@host",
        "user%40host",
        "repo?access_token=mock",
        "repo#fragment",
        "repo%3Fservice",
        "repo%2F..",
        "repo\\..",
        "repo\nheader",
        "repo\rheader",
        "host:443",
        "https%3A%2F%2Fexample.com",
        "repo/../other",
        "repo.git/objects",
        ".",
        "..",
    ];
    for component in bad {
        assert!(public_github_endpoint(component, "repo").is_err());
        assert!(public_github_endpoint("owner", component).is_err());
    }
    assert_eq!(
        public_github_endpoint("owner-with-dash", "repo_name").unwrap(),
        "https://github.com/owner-with-dash/repo_name.git/info/refs?service=git-upload-pack"
    );
}
