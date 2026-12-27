//! Existing genuine Git bytes through the private fake credentialed transport;
//! no network, real credentials, or remote mutation.
use super::*;
use crate::{
    git_authenticated_transport::fixture_approved_authenticated_note,
    git_checkout_rehearsal::{CheckoutSelection, prepare_private_checkout},
    git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
    memory_library::MemoryLibrary,
};

#[test]
fn authenticated_private_copy_does_not_upgrade_matching_local_checkout_origin() {
    let temp = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(temp.path());
    let artifact = fixture_approved_authenticated_note();
    let expected = artifact.body().to_owned();
    let review = library.prepare_authenticated_git_import(artifact).unwrap();
    let approval = review.digest().to_owned();
    let id = library
        .import_approved_authenticated_git_note(review, &approval)
        .unwrap()
        .0;
    let private = library.get(id).unwrap();
    let auth = private.authenticated_git_source().unwrap();
    assert!(private.git_source().is_none());
    assert!(private.project_ids.is_empty());

    let ad = include_bytes!("../fixtures/upload-pack/shallow-advertisement.bin");
    let response = include_bytes!("../fixtures/upload-pack/shallow-response.bin");
    let request = prepare_shallow_branch_fetch(ad, auth.branch()).unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, response).unwrap(),
    )
    .unwrap();
    let local = VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        auth.owner(),
        auth.repo(),
        auth.branch(),
        auth.commit_id(),
    )
    .unwrap();
    let plan = prepare_private_checkout(
        &local,
        auth.commit_id(),
        "review-001",
        &[CheckoutSelection {
            path: auth.path(),
            blob_id: auth.blob_id(),
        }],
    )
    .unwrap();
    assert_eq!(plan.manifest().origin(), GitNoteOrigin::LocalSnapshot);
    assert_eq!(plan.review_note_body(0), Some(expected.as_str()));
    assert!(
        library
            .get(id)
            .unwrap()
            .authenticated_git_source()
            .is_some()
    );
    assert!(!temp.path().join("review-001").exists());
}
