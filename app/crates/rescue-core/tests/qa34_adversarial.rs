//! Independent protocol and exact replacement review regression fixtures.
//! Only temporary Git repositories; no real tokens, remote calls or writes.
use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_receive_rehearsal::{
        LocalReceivePackStatus, prepare_local_receive_pack_rehearsal,
        verify_local_receive_pack_report,
    },
    git_write_plan::{
        GitCommitReview, GitNoteWriteSelection, GitWriteLease, prepare_git_note_write_plan,
    },
    memory_library::MemoryLibrary,
    memory_sync_state::SyncStateStore,
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn git(repo: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "QA")
        .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
        .env("GIT_COMMITTER_NAME", "QA")
        .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
        .env_remove("GIT_PROTOCOL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "git fixture {:?}", args);
    out.stdout
}
fn git_text(repo: &Path, args: &[&str]) -> String {
    String::from_utf8(git(repo, args, b""))
        .unwrap()
        .trim()
        .into()
}
fn fixture() -> (tempfile::TempDir, Vec<u8>, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    git(
        p,
        &["init", "-q", "-b", "main", "--object-format=sha1"],
        b"",
    );
    for folder in ["Docs", "Mirror"] {
        fs::create_dir(p.join(folder)).unwrap();
        fs::write(p.join(folder).join("Note.md"), b"same note\n").unwrap();
    }
    fs::write(p.join("Top.md"), b"PRIVATE_UNSELECTED_CANARY").unwrap();
    git(p, &["add", "-A"], b"");
    git(p, &["commit", "-qm", "fixture"], b"");
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git(
        p,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    ));
    let request = prepare_shallow_branch_fetch(&ad, "main").unwrap();
    let response = git(
        p,
        &["upload-pack", "--stateless-rpc", "."],
        request.as_bytes(),
    );
    (dir, ad, response)
}
fn pack(ad: &[u8], response: &[u8]) -> DecodedPack {
    let req = prepare_shallow_branch_fetch(ad, "main").unwrap();
    decode_fetch_pack(&req, &verify_fetch_envelope(&req, response).unwrap()).unwrap()
}
fn provider_copy(lib: &MemoryLibrary, path: &str, body: &[u8]) -> u64 {
    let review = lib
        .prepare_provider_import("fixture.docs", "opaque-root", path, path, body)
        .unwrap();
    let id = lib.commit_provider_import(review).unwrap().0;
    lib.set_project_link(id, "p", false, true).unwrap();
    id
}

fn packet(line: &[u8]) -> Vec<u8> {
    [format!("{:04x}", line.len() + 4).as_bytes(), line].concat()
}

#[test]
fn exact_advertised_ref_and_lease_gate_rehearsal_and_report_not_authority() {
    let (repo, ad, response) = fixture();
    let p = repo.path();
    let pack = pack(&ad, &response);
    let tip = pack.wanted_commit();
    let blob = git_text(p, &["rev-parse", "HEAD:Docs/Note.md"]);
    let index = fs::read(p.join(".git/index")).unwrap();
    let lease = GitWriteLease {
        owner: "owner",
        repo: "repo",
        branch: "main",
        observed_tip: tip,
    };
    let approved = || {
        let plan = prepare_git_note_write_plan(
            &pack,
            GitNoteWriteSelection {
                owner: "owner",
                repo: "repo",
                branch: "main",
                reviewed_old_commit: tip,
                path: "Docs/Note.md",
                reviewed_old_blob: &blob,
            },
            "replacement\r\n",
            GitCommitReview {
                author_name: "Fixture",
                author_email: "fixture@example.invalid",
                unix_seconds: 1700000000,
                timezone: "+0000",
                message: "fixture",
            },
        )
        .unwrap();
        let digest = plan.digest().to_owned();
        plan.confirm(&digest, lease).unwrap()
    };
    let ad = git(
        p,
        &["receive-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    );
    for changed in [
        GitWriteLease {
            owner: "Owner",
            ..lease
        },
        GitWriteLease {
            repo: "Repo",
            ..lease
        },
        GitWriteLease {
            branch: "Main",
            ..lease
        },
        GitWriteLease {
            observed_tip: "1111111111111111111111111111111111111111",
            ..lease
        },
    ] {
        assert!(prepare_local_receive_pack_rehearsal(approved(), changed, &ad).is_err());
    }
    let prepared = prepare_local_receive_pack_rehearsal(approved(), lease, &ad).unwrap();
    let unpack_ok = packet(b"unpack ok\n");
    let accepted = packet(b"ok refs/heads/main\n");
    let wrong_ref = packet(b"ok refs/heads/Main\n");
    let rejected = packet(b"ng refs/heads/main PRIVATE_REASON_CANARY\n");
    let unpack_error = packet(b"unpack PRIVATE_UNPACK_CANARY\n");
    assert_eq!(
        verify_local_receive_pack_report(&prepared, &[&unpack_ok[..], &accepted, b"0000"].concat())
            .unwrap(),
        LocalReceivePackStatus::ReportedAccepted
    );
    // A report is only a claim. No receive process is ever invoked by this test.
    assert_eq!(git_text(p, &["rev-parse", "HEAD"]), tip);
    assert_eq!(
        verify_local_receive_pack_report(
            &prepared,
            &[&unpack_error[..], &rejected, b"0000"].concat()
        )
        .unwrap(),
        LocalReceivePackStatus::ReportedRejected
    );
    for malformed in [
        [&unpack_ok[..], &wrong_ref, b"0000"].concat(),
        [&unpack_ok[..], &accepted, &rejected, b"0000"].concat(),
        [&unpack_error[..], &accepted, b"0000"].concat(),
        [&unpack_ok[..], &accepted].concat(),
        [&unpack_ok[..], b"0000"].concat(),
    ] {
        let error = verify_local_receive_pack_report(&prepared, &malformed)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("PRIVATE_"));
    }
    assert_eq!(git_text(p, &["rev-parse", "HEAD"]), tip);
    assert_eq!(fs::read(p.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(p.join("Docs/Note.md")).unwrap(), b"same note\n");
    assert!(git(p, &["status", "--porcelain"], b"").is_empty());
}

#[test]
fn replacement_draft_escapes_invisible_bytes_without_changing_exact_blob() {
    let (_repo, ad, response) = fixture();
    let pack = pack(&ad, &response);
    let tip = pack.wanted_commit().to_owned();
    let remote =
        VerifiedPublicGitSnapshot::from_local_snapshot(pack, "owner", "repo", "main", &tip)
            .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    db.save(&Project::new("p", "Private Project").unwrap(), None)
        .unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let anchor = provider_copy(&lib, "Anchor.md", b"anchor");
    let body = "\u{feff}PRIVATE_EXACT_CANARY\r\nLiteral \\u{202e}\nActual \u{202e}e\u{301} 🙂";
    let selected = provider_copy(&lib, "Docs/Note.md", body.as_bytes());
    let state = SyncStateStore::new(dir.path());
    let review = state
        .prepare_association(&db, "p", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let association = state
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let draft = state
        .prepare_replacement_draft(
            &db,
            "p",
            association.revision(),
            &remote,
            selected,
            &GitCommitReview {
                author_name: "Fixture",
                author_email: "fixture@example.invalid",
                unix_seconds: 1700000000,
                timezone: "+0000",
                message: "fixture exact review",
            },
        )
        .unwrap();
    assert_eq!(
        draft.display_body(),
        "\\u{feff}PRIVATE_EXACT_CANARY\\u{d}\nLiteral \\\\u{202e}\nActual \\u{202e}e\u{301} 🙂"
    );
    assert_eq!(
        draft.write_plan().replacement_body().as_bytes(),
        body.as_bytes()
    );
    assert!(!draft.as_str().contains("PRIVATE_EXACT_CANARY"));
    let digest = draft.digest().to_owned();
    let intent = state
        .confirm_replacement_draft(&db, draft, &remote, &digest)
        .unwrap();
    let replacement = intent
        .objects()
        .iter()
        .find(|o| o.object_id() == intent.new_blob_id())
        .unwrap();
    assert_eq!(replacement.as_bytes(), body.as_bytes());
    assert!(
        !serde_json::to_string(intent.intent())
            .unwrap()
            .contains("PRIVATE_EXACT_CANARY")
    );
}
