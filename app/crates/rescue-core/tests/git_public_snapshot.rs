use rescue_core::{
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_note_review::{GitNoteOrigin, GitNoteReview, GitNoteSelection},
    git_public_snapshot::{PublicGitNoteCandidate, VerifiedPublicGitSnapshot},
};

const AD: &[u8] = include_bytes!("fixtures/upload-pack/shallow-advertisement.bin");
const RESPONSE: &[u8] = include_bytes!("fixtures/upload-pack/shallow-response.bin");
const OWNER: &str = "fixture-owner";
const REPO: &str = "fixture-repo";
const BRANCH: &str = "main";
const BLOB: &str = "f1613c438267cc9e34d1b3f0b232e090ceb749f0";
fn oid() -> &'static str {
    include_str!("fixtures/upload-pack/shallow-oid.txt").trim()
}
fn pack() -> DecodedPack {
    let req = prepare_shallow_branch_fetch(AD, BRANCH).unwrap();
    decode_fetch_pack(&req, &verify_fetch_envelope(&req, RESPONSE).unwrap()).unwrap()
}
fn selection() -> GitNoteSelection<'static> {
    GitNoteSelection {
        owner: OWNER,
        repo: REPO,
        branch: BRANCH,
        commit_id: oid(),
        path: "Note.md",
        blob_id: BLOB,
    }
}

#[test]
fn local_fixture_source_never_claims_remote_attestation_and_binds_body() {
    let candidate = PublicGitNoteCandidate::from_local_snapshot(pack(), selection()).unwrap();
    assert_eq!(
        candidate.review().source().origin(),
        GitNoteOrigin::LocalSnapshot
    );
    assert_eq!(candidate.review().source().owner(), OWNER);
    assert_eq!(candidate.review().source().repo(), REPO);
    assert_eq!(candidate.review().source().branch(), BRANCH);
    assert_eq!(candidate.review().source().commit_id(), oid());
    assert_eq!(candidate.review().source().blob_id(), BLOB);
    assert_eq!(candidate.review().source().path(), "Note.md");
    assert_eq!(candidate.review().body(), "fixture current note\n");
    let digest = candidate.review().digest().to_owned();
    let approved = candidate.confirm(&digest).unwrap();
    assert_eq!(approved.source().origin(), GitNoteOrigin::LocalSnapshot);
    assert_eq!(approved.body(), "fixture current note\n");
    assert_eq!(approved.digest(), digest);
}

#[test]
fn exact_source_snapshot_retained_before_selection() {
    let snapshot =
        VerifiedPublicGitSnapshot::from_local_snapshot(pack(), OWNER, REPO, BRANCH, oid()).unwrap();
    assert_eq!(snapshot.source().origin(), GitNoteOrigin::LocalSnapshot);
    assert_eq!(snapshot.source().owner(), OWNER);
    assert_eq!(snapshot.source().repo(), REPO);
    assert_eq!(snapshot.source().branch(), BRANCH);
    assert_eq!(snapshot.source().commit_id(), oid());
    assert_eq!(snapshot.snapshot().markdown()[0].path(), "Note.md");
    let candidate = snapshot.select_note("Note.md", BLOB).unwrap();
    assert_eq!(
        candidate.review().source().origin(),
        GitNoteOrigin::LocalSnapshot
    );
    assert_eq!(candidate.review().body(), "fixture current note\n");
}

#[test]
fn malformed_identity_wrong_tip_wrong_path_or_blob_and_digest_reject() {
    let selected = selection();
    for changed in [
        GitNoteSelection {
            owner: "../owner",
            ..selected
        },
        GitNoteSelection {
            repo: "repo?x=1",
            ..selected
        },
        GitNoteSelection {
            branch: "../main",
            ..selected
        },
        GitNoteSelection {
            commit_id: "1111111111111111111111111111111111111111",
            ..selected
        },
        GitNoteSelection {
            path: "Other.md",
            ..selected
        },
        GitNoteSelection {
            path: "../Note.md",
            ..selected
        },
        GitNoteSelection {
            blob_id: "1111111111111111111111111111111111111111",
            ..selected
        },
        GitNoteSelection {
            blob_id: oid(),
            ..selected
        },
    ] {
        assert!(PublicGitNoteCandidate::from_local_snapshot(pack(), changed).is_err());
    }
    let candidate = PublicGitNoteCandidate::from_local_snapshot(pack(), selected).unwrap();
    assert!(candidate.confirm("wrong approval").is_err());
    let review = GitNoteReview::prepare(&pack(), selected).unwrap();
    assert_eq!(review.source().origin(), GitNoteOrigin::LocalSnapshot);
}

#[cfg(feature = "remote-https")]
#[test]
fn malformed_public_note_selection_is_rejected_without_network() {
    use rescue_core::git_public_snapshot::fetch_public_git_note;
    let result = fetch_public_git_note(OWNER, REPO, BRANCH, oid(), "../Note.md", BLOB);
    assert!(matches!(result, Err(error) if error.to_string().contains("path")));
    let result = fetch_public_git_note(OWNER, REPO, BRANCH, oid(), "Note.md", "not-a-blob");
    assert!(matches!(result, Err(error) if error.to_string().contains("blob")));
}
