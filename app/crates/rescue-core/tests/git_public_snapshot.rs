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

#[test]
fn exact_public_snapshot_checkout_candidates_omit_credential_like_and_hidden_paths() {
    let ad = include_bytes!("fixtures/upload-pack/public-path-eligibility-ad.bin");
    let response = include_bytes!("fixtures/upload-pack/public-path-eligibility-response.bin");
    let oid = include_str!("fixtures/upload-pack/public-path-eligibility-oid.txt").trim();
    let snapshot = || {
        let request = prepare_shallow_branch_fetch(ad, BRANCH).unwrap();
        let pack = decode_fetch_pack(
            &request,
            &verify_fetch_envelope(&request, response).unwrap(),
        )
        .unwrap();
        VerifiedPublicGitSnapshot::from_local_snapshot(pack, OWNER, REPO, BRANCH, oid).unwrap()
    };
    let tree = snapshot();
    let eligible = tree.snapshot().markdown();
    assert_eq!(
        eligible.iter().map(|note| note.path()).collect::<Vec<_>>(),
        ["Docs/Alias.md", "Note.md"]
    );
    assert_eq!(tree.snapshot().skipped_markdown_count(), 3);
    let blob = eligible[0].object_id().to_owned();
    assert_eq!(eligible[1].object_id(), blob);
    for path in [
        ".Hidden.md",
        "ghp_fixture_only.md",
        "GITHUB_PAT_fixture_only/Note.md",
        "note.md",
        "Missing.md",
    ] {
        assert!(snapshot().select_note(path, &blob).is_err());
    }
    let a = snapshot().select_note("Docs/Alias.md", &blob).unwrap();
    let b = snapshot().select_note("Note.md", &blob).unwrap();
    assert_eq!(a.review().body(), b.review().body());
    assert_ne!(a.review().digest(), b.review().digest());
    assert!(a.confirm(b.review().digest()).is_err());
}

#[test]
fn credential_shaped_anonymous_endpoint_rejected_without_network() {
    use rescue_core::git_remote::public_github_endpoint;
    for label in ["ghp_fixture_only", "GITHUB_PAT_fixture_only"] {
        assert!(public_github_endpoint(label, REPO).is_err());
        assert!(public_github_endpoint(OWNER, label).is_err());
    }
    assert!(public_github_endpoint("normal-owner", "normal_repo.1").is_ok());
}

#[cfg(feature = "remote-https")]
#[test]
fn credential_like_selected_note_path_and_branch_are_rejected_by_preflight() {
    use rescue_core::git_fetch_transport::prepare_public_fetch_request;
    use rescue_core::git_public_snapshot::fetch_public_git_note;
    use rescue_core::git_remote::RemoteRefs;
    // This exact known-ineligible path is rejected before any transport.
    let result = fetch_public_git_note(OWNER, REPO, BRANCH, oid(), "ghp_fixture_only.md", BLOB);
    assert!(matches!(result, Err(error) if error.to_string().contains("credential-like")));
    let branch = "topic/github_pat_fixture_only";
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [(branch.into(), oid().into())].into(),
    };
    assert!(prepare_public_fetch_request(OWNER, REPO, &refs, branch, oid()).is_err());
}

#[test]
fn genuine_multinote_history_exact_selection_rejects_visually_hidden_and_case_aliases() {
    use std::{
        fs,
        io::Write,
        process::{Command, Stdio},
    };
    let temp = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(temp.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(output.status.success());
        output.stdout
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    git(&["config", "user.name", "Fixture"]);
    git(&["config", "user.email", "fixture@example.invalid"]);
    fs::create_dir(temp.path().join("Docs")).unwrap();
    fs::create_dir(temp.path().join("Folder.md")).unwrap();
    fs::write(temp.path().join("Note.md"), "old body\n").unwrap();
    fs::write(temp.path().join("Docs/Other.md"), "other body\n").unwrap();
    fs::write(temp.path().join("Folder.md/Child.md"), "child body\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "first"]);
    let text = |args: &[&str]| String::from_utf8(git(args)).unwrap().trim().to_owned();
    let old = text(&["rev-parse", "HEAD:Note.md"]);
    fs::write(temp.path().join("Note.md"), "new body\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "second"]);
    let snapshot = || {
        let ad = git(&["upload-pack", "--stateless-rpc", "--advertise-refs", "."]);
        let ad = [b"001e# service=git-upload-pack\n0000".as_slice(), &ad].concat();
        let request = prepare_shallow_branch_fetch(&ad, BRANCH).unwrap();
        let mut process = Command::new("git")
            .current_dir(temp.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["upload-pack", "--stateless-rpc", "."])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        process
            .stdin
            .take()
            .unwrap()
            .write_all(request.as_bytes())
            .unwrap();
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success());
        let pack = decode_fetch_pack(
            &request,
            &verify_fetch_envelope(&request, &output.stdout).unwrap(),
        )
        .unwrap();
        VerifiedPublicGitSnapshot::from_local_snapshot(
            pack,
            OWNER,
            REPO,
            BRANCH,
            request.object_id(),
        )
    };
    let current = snapshot().unwrap();
    let candidates = current.snapshot().markdown();
    assert_eq!(
        candidates
            .iter()
            .map(|entry| entry.path())
            .collect::<Vec<_>>(),
        ["Docs/Other.md", "Folder.md/Child.md", "Note.md"]
    );
    let current_blob = candidates[2].object_id().to_owned();
    let other_blob = candidates[0].object_id().to_owned();
    assert!(snapshot().unwrap().select_note("Note.md", &old).is_err());
    assert!(
        snapshot()
            .unwrap()
            .select_note("Note.md", &other_blob)
            .is_err()
    );
    assert!(
        snapshot()
            .unwrap()
            .select_note("Folder.md", &current_blob)
            .is_err()
    );
    assert_eq!(
        snapshot()
            .unwrap()
            .select_note("Note.md", &current_blob)
            .unwrap()
            .review()
            .body(),
        "new body\n"
    );

    // Git accepts a file and differently cased directory with the same label.
    fs::create_dir(temp.path().join("note.md")).unwrap();
    fs::write(temp.path().join("note.md/Child.md"), "collision\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "case collision"]);
    assert!(snapshot().is_err());
    fs::remove_dir_all(temp.path().join("note.md")).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "remove collision"]);
    // Different filenames under colliding directory prefixes must not make
    // the prefix alias acceptable even though complete paths are distinct.
    fs::create_dir(temp.path().join("docs")).unwrap();
    fs::write(temp.path().join("docs/Distinct.md"), "directory alias\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "directory prefix alias"]);
    assert!(snapshot().is_err());
    fs::remove_dir_all(temp.path().join("docs")).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "remove directory alias"]);
    // Soft hyphen is usually invisible in unbroken text, making a second
    // filename indistinguishable from the existing exact review label.
    fs::write(temp.path().join("No\u{00ad}te.md"), "ambiguous\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "invisible alias"]);
    assert!(snapshot().is_err());
}

#[test]
fn genuine_multinote_plan_preserves_exact_utf8_bom_crlf_and_capacity_without_publication() {
    use rescue_core::git_checkout_rehearsal::{
        CheckoutSelection, MAX_CHECKOUT_BYTES, MAX_CHECKOUT_NOTES, prepare_private_checkout,
    };
    use rescue_core::memory_library::MAX_NOTE_BYTES;
    use std::{
        fs,
        io::Write,
        process::{Command, Stdio},
    };
    let temp = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(temp.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(output.status.success());
        output.stdout
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    git(&["config", "user.name", "Fixture"]);
    git(&["config", "user.email", "fixture@example.invalid"]);
    git(&["config", "core.autocrlf", "false"]);
    fs::create_dir(temp.path().join("Docs")).unwrap();
    let mut body = "\u{feff}Résumé 🍃\r\n\t".as_bytes().to_vec();
    body.resize(MAX_NOTE_BYTES, b'x');
    for i in 0..=MAX_CHECKOUT_NOTES {
        fs::write(temp.path().join(format!("Docs/Note{i:02}.md")), &body).unwrap();
    }
    fs::write(temp.path().join("Docs/Invalid.md"), b"not\0eligible").unwrap();
    fs::write(
        temp.path().join("Docs/ghp_fixture.md"),
        b"synthetic excluded",
    )
    .unwrap();
    fs::write(
        temp.path().join("Docs/TooLarge.md"),
        [body.as_slice(), b"x"].concat(),
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "bounded exact notes"]);
    let ad = [
        b"001e# service=git-upload-pack\n0000".as_slice(),
        &git(&["upload-pack", "--stateless-rpc", "--advertise-refs", "."]),
    ]
    .concat();
    let request = prepare_shallow_branch_fetch(&ad, BRANCH).unwrap();
    let mut process = Command::new("git")
        .current_dir(temp.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(["upload-pack", "--stateless-rpc", "."])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    process
        .stdin
        .take()
        .unwrap()
        .write_all(request.as_bytes())
        .unwrap();
    let output = process.wait_with_output().unwrap();
    assert!(output.status.success());
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, &output.stdout).unwrap(),
    )
    .unwrap();
    let snapshot = VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        OWNER,
        REPO,
        BRANCH,
        request.object_id(),
    )
    .unwrap();
    let candidates = snapshot.snapshot().markdown();
    assert_eq!(candidates.len(), MAX_CHECKOUT_NOTES + 1);
    assert_eq!(snapshot.snapshot().skipped_markdown_count(), 3);
    let mut selections: Vec<_> = candidates
        .iter()
        .map(|note| CheckoutSelection {
            path: note.path(),
            blob_id: note.object_id(),
        })
        .collect();
    let tip = snapshot.source().commit_id();
    assert!(prepare_private_checkout(&snapshot, tip, "review-001", &selections).is_err());
    selections.pop();
    let plan = prepare_private_checkout(&snapshot, tip, "review-001", &selections).unwrap();
    assert_eq!(
        plan.manifest()
            .entries()
            .iter()
            .map(|entry| entry.byte_count())
            .sum::<usize>(),
        MAX_CHECKOUT_BYTES
    );
    for (i, selection) in selections.iter().enumerate() {
        assert_eq!(plan.manifest().entries()[i].path(), selection.path);
        assert_eq!(plan.review_note_body(i).unwrap().as_bytes(), body);
    }
    assert!(plan.review_note_body(MAX_CHECKOUT_NOTES).is_none());
    selections.reverse();
    let reversed = prepare_private_checkout(&snapshot, tip, "review-001", &selections).unwrap();
    assert_eq!(plan.digest(), reversed.digest());
    let another_destination =
        prepare_private_checkout(&snapshot, tip, "review-002", &selections).unwrap();
    assert_ne!(plan.digest(), another_destination.digest());
    assert!(plan.confirm(another_destination.digest()).is_err());
    assert!(prepare_private_checkout(&snapshot, tip, "../review", &selections).is_err());
    assert!(!temp.path().join("review-001").exists());
    assert!(!temp.path().join("review-002").exists());
    assert!(git(&["status", "--porcelain"]).is_empty());
}
