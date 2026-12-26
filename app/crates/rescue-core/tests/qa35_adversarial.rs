//! Independent journal and pre-transport scope regression fixtures.
//! Only temporary Git repositories; no real tokens, remote calls or writes.
use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_receive_rehearsal::prepare_local_receive_pack_rehearsal,
    git_write_plan::{GitCommitReview, GitWriteLease},
    memory_library::MemoryLibrary,
    memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus, SyncStateStore},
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

fn commit_review(message: &str) -> GitCommitReview<'_> {
    GitCommitReview {
        author_name: "Fixture",
        author_email: "fixture@example.invalid",
        unix_seconds: 1700000000,
        timezone: "+0000",
        message,
    }
}

#[test]
fn journal_report_classification_survives_reopen_and_rejects_wrong_plan() {
    let (repo, ad, response) = fixture();
    let old = pack(&ad, &response).wanted_commit().to_owned();
    let remote = VerifiedPublicGitSnapshot::from_local_snapshot(
        pack(&ad, &response),
        "owner",
        "repo",
        "main",
        &old,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    db.save(&Project::new("p", "Private Project").unwrap(), None)
        .unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let anchor = provider_copy(&lib, "Anchor.md", b"anchor");
    let selected = provider_copy(&lib, "Docs/Note.md", b"PRIVATE_JOURNAL_BODY_CANARY");
    let state = SyncStateStore::new(dir.path());
    let review = state
        .prepare_association(&db, "p", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let association = state
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let receive_ad = git(
        repo.path(),
        &["receive-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    );
    let lease = GitWriteLease {
        owner: "owner",
        repo: "repo",
        branch: "main",
        observed_tip: &old,
    };
    for (message, report, expected) in [
        (
            "PRIVATE_JOURNAL_COMMIT_ONE",
            [
                &packet(b"unpack ok\n")[..],
                &packet(b"ng refs/heads/main PRIVATE_PROVIDER_REASON\n"),
                b"0000",
            ]
            .concat(),
            SyncAttemptStatus::Rejected,
        ),
        (
            "PRIVATE_JOURNAL_COMMIT_TWO",
            [
                &packet(b"unpack ok\n")[..],
                &packet(b"ok refs/heads/main\n"),
            ]
            .concat(),
            SyncAttemptStatus::Uncertain,
        ),
        (
            "PRIVATE_JOURNAL_COMMIT_THREE",
            [
                &packet(b"unpack ok\n")[..],
                &packet(b"ok refs/heads/main\n"),
                b"0000",
            ]
            .concat(),
            SyncAttemptStatus::ReportAccepted,
        ),
    ] {
        let draft = || {
            state
                .prepare_replacement_draft(
                    &db,
                    "p",
                    association.revision(),
                    &remote,
                    selected,
                    &commit_review(message),
                )
                .unwrap()
        };
        // Independently prepared alternate commit has the same branch, path, old
        // tip, and body but a different new commit and approval digest.
        let alternate = state
            .prepare_replacement_draft(
                &db,
                "p",
                association.revision(),
                &remote,
                selected,
                &commit_review("other commit"),
            )
            .unwrap();
        let alternate_digest = alternate.digest().to_owned();
        let alternate_intent = state
            .confirm_replacement_draft(&db, alternate, &remote, &alternate_digest)
            .unwrap();
        let alternate_rehearsal =
            prepare_local_receive_pack_rehearsal(alternate_intent, lease, &receive_ad).unwrap();
        let d = draft();
        let digest = d.digest().to_owned();
        let (record, intent) = state
            .confirm_replacement_attempt(&db, d, &remote, &digest)
            .unwrap()
            .into_parts();
        assert_eq!(record.status(), SyncAttemptStatus::Planned);
        assert!(
            state
                .record_local_rehearsal_report(
                    &db,
                    "p",
                    record.sequence(),
                    record.revision(),
                    &alternate_rehearsal,
                    &report
                )
                .is_err()
        );
        let rehearsal = prepare_local_receive_pack_rehearsal(intent, lease, &receive_ad).unwrap();
        let result = state
            .record_local_rehearsal_report(
                &db,
                "p",
                record.sequence(),
                record.revision(),
                &rehearsal,
                &report,
            )
            .unwrap();
        assert_eq!(result.status(), expected);
        assert_eq!(result.evidence(), SyncAttemptEvidence::LocalRehearsalReport);
        assert!(result.observed_tip().is_none());
        let reopened = SyncStateStore::new(dir.path());
        assert_eq!(reopened.attempts(&db, "p").unwrap()[0].status(), expected);
        assert!(
            reopened
                .record_local_rehearsal_report(
                    &db,
                    "p",
                    record.sequence(),
                    record.revision(),
                    &rehearsal,
                    &report
                )
                .is_err()
        );
        assert!(
            reopened
                .cancel_planned_attempt(&db, "p", result.sequence(), result.revision())
                .is_err()
        );
        if expected != SyncAttemptStatus::Rejected {
            assert!(
                reopened
                    .prepare_replacement_draft(
                        &db,
                        "p",
                        association.revision(),
                        &remote,
                        selected,
                        &commit_review("blocked")
                    )
                    .is_err()
            );
            let resolved = reopened
                .reconcile_local_attempt(&db, "p", result.sequence(), result.revision(), &remote)
                .unwrap();
            assert_eq!(resolved.status(), SyncAttemptStatus::NotSent);
            assert_eq!(
                resolved.evidence(),
                SyncAttemptEvidence::LocalSnapshotReconciled
            );
            assert_eq!(resolved.observed_tip(), Some(old.as_str()));
        } else {
            assert!(
                reopened
                    .reconcile_local_attempt(
                        &db,
                        "p",
                        result.sequence(),
                        result.revision(),
                        &remote
                    )
                    .is_err()
            );
        }
        let replay = draft();
        let replay_digest = replay.digest().to_owned();
        assert!(
            reopened
                .confirm_replacement_attempt(&db, replay, &remote, &replay_digest)
                .is_err()
        );
    }
    let records = state.attempts(&db, "p").unwrap();
    assert_eq!(records.len(), 3);
    let disk = fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
    for marker in [
        "PRIVATE_JOURNAL_BODY_CANARY",
        "PRIVATE_JOURNAL_COMMIT",
        "PRIVATE_PROVIDER_REASON",
        "fixture@example.invalid",
    ] {
        assert!(!disk.contains(marker));
    }
    assert_eq!(git_text(repo.path(), &["rev-parse", "HEAD"]), old);
    assert!(git(repo.path(), &["status", "--porcelain"], b"").is_empty());
}

#[cfg(feature = "authenticated-git")]
#[test]
fn mismatched_write_scope_or_token_in_object_fails_before_https() {
    use rescue_core::git_authenticated_write_transport::{
        GitWriteCredentials, GitWriteError, GitWriteScope, authorize_github_single_note_write,
        execute_authenticated_git_note_write,
    };
    use rescue_core::git_write_plan::{GitNoteWriteSelection, prepare_git_note_write_plan};
    let (repo, ad, response) = fixture();
    let pack = pack(&ad, &response);
    let old = pack.wanted_commit();
    let blob = git_text(repo.path(), &["rev-parse", "HEAD:Docs/Note.md"]);
    let lease = GitWriteLease {
        owner: "owner",
        repo: "repo",
        branch: "main",
        observed_tip: old,
    };
    let plan = |body: &str, message: &str| {
        prepare_git_note_write_plan(
            &pack,
            GitNoteWriteSelection {
                owner: "owner",
                repo: "repo",
                branch: "main",
                reviewed_old_commit: old,
                path: "Docs/Note.md",
                reviewed_old_blob: &blob,
            },
            body,
            commit_review(message),
        )
        .unwrap()
    };
    const TOKEN: &str = "fixture_canary_not_a_real_token";
    let creds = || GitWriteCredentials::new("fixture", TOKEN.into()).unwrap();
    let baseline = plan("new body", "reviewed commit");
    let scope = GitWriteScope {
        owner: "owner",
        repo: "repo",
        branch: "main",
        path: "Docs/Note.md",
        reviewed_old_oid: old,
        reviewed_new_oid: baseline.intent().new_oid(),
        approved_digest: baseline.digest(),
    };
    let other = plan("new body", "different commit metadata");
    let other_digest = other.digest().to_owned();
    let grant = authorize_github_single_note_write(scope, creds()).unwrap();
    let wrong =
        execute_authenticated_git_note_write(grant, other.confirm(&other_digest, lease).unwrap());
    assert!(matches!(wrong, Err(GitWriteError::ReviewMismatch)));
    for altered in [
        GitWriteScope {
            path: "Mirror/Note.md",
            ..scope
        },
        GitWriteScope {
            branch: "Main",
            ..scope
        },
        GitWriteScope {
            repo: "Repo",
            ..scope
        },
        GitWriteScope {
            reviewed_old_oid: "1111111111111111111111111111111111111111",
            ..scope
        },
        GitWriteScope {
            reviewed_new_oid: "2222222222222222222222222222222222222222",
            ..scope
        },
        GitWriteScope {
            approved_digest: "3333333333333333333333333333333333333333333333333333333333333333",
            ..scope
        },
    ] {
        let p = plan("new body", "reviewed commit");
        let digest = p.digest().to_owned();
        let grant = authorize_github_single_note_write(altered, creds()).unwrap();
        let out = execute_authenticated_git_note_write(grant, p.confirm(&digest, lease).unwrap());
        assert!(matches!(out, Err(GitWriteError::ReviewMismatch)));
    }
    // The current credential may not inadvertently appear in *any* generated
    // object, including reviewed commit message, even when all scope IDs match.
    for (body, message) in [(TOKEN, "reviewed commit"), ("new body", TOKEN)] {
        let p = plan(body, message);
        let digest = p.digest().to_owned();
        let grant = authorize_github_single_note_write(
            GitWriteScope {
                reviewed_new_oid: p.intent().new_oid(),
                approved_digest: p.digest(),
                ..scope
            },
            creds(),
        )
        .unwrap();
        let err = execute_authenticated_git_note_write(grant, p.confirm(&digest, lease).unwrap());
        match err {
            Err(e) => {
                assert_eq!(e, GitWriteError::CredentialInPlan);
                assert!(!e.to_string().contains(TOKEN));
            }
            Ok(_) => panic!("credential-containing fixture unexpectedly authorized"),
        }
    }
    assert!(git(repo.path(), &["status", "--porcelain"], b"").is_empty());
}
