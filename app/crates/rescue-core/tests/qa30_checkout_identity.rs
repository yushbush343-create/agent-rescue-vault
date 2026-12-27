//! Offline integration fixture: checkout source is a verified immutable tree,
//! not a private memory copy or caller-supplied origin label.
use rescue_core::{
    git_checkout_rehearsal::{CheckoutSelection, prepare_private_checkout},
    git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
    git_note_review::GitNoteOrigin,
    git_public_snapshot::VerifiedPublicGitSnapshot,
};

#[test]
fn local_pack_plan_cannot_relabel_origin_or_expand_selection() {
    let ad = include_bytes!("fixtures/upload-pack/public-path-eligibility-ad.bin");
    let response = include_bytes!("fixtures/upload-pack/public-path-eligibility-response.bin");
    let request = prepare_shallow_branch_fetch(ad, "main").unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, response).unwrap(),
    )
    .unwrap();
    let snapshot = VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        "fixture-owner",
        "fixture-repo",
        "main",
        request.object_id(),
    )
    .unwrap();
    let note = &snapshot.snapshot().markdown()[0];
    let chosen = CheckoutSelection {
        path: note.path(),
        blob_id: note.object_id(),
    };
    let plan =
        prepare_private_checkout(&snapshot, request.object_id(), "review-001", &[chosen]).unwrap();
    assert_eq!(plan.manifest().origin(), GitNoteOrigin::LocalSnapshot);
    assert_eq!(plan.manifest().entries().len(), 1);
    assert_eq!(plan.manifest().entries()[0].path(), "Docs/Alias.md");
    assert_eq!(plan.review_note_body(0), Some("same synthetic note\n"));
    assert!(plan.review_note_body(1).is_none());
    for path in [
        "ghp_fixture_only.md",
        "GITHUB_PAT_fixture_only/Note.md",
        ".Hidden.md",
        "docs/Alias.md",
    ] {
        assert!(
            prepare_private_checkout(
                &snapshot,
                request.object_id(),
                "review-001",
                &[CheckoutSelection {
                    path,
                    blob_id: chosen.blob_id
                }]
            )
            .is_err()
        );
    }
    assert!(
        prepare_private_checkout(
            &snapshot,
            request.object_id(),
            "ghp_fixture_only",
            &[chosen]
        )
        .is_err()
    );
    let alias = &snapshot.snapshot().markdown()[1];
    let alternate = prepare_private_checkout(
        &snapshot,
        request.object_id(),
        "review-001",
        &[CheckoutSelection {
            path: alias.path(),
            blob_id: alias.object_id(),
        }],
    )
    .unwrap();
    assert_eq!(alternate.review_note_body(0), plan.review_note_body(0));
    assert_ne!(alternate.digest(), plan.digest());
    assert!(plan.confirm(alternate.digest()).is_err());
}
