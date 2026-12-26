#![cfg(feature = "authenticated-git")]
//! Final facade-level credential failure and journal regression.
//! Only temporary Git repositories; no real tokens, remote calls or writes.
use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_write_plan::GitCommitReview,
    memory_library::MemoryLibrary,
    memory_sync_state::{SyncAttemptStatus, SyncStateStore},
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

fn review() -> GitCommitReview<'static> {
    GitCommitReview {
        author_name: "Fixture",
        author_email: "fixture@example.invalid",
        unix_seconds: 1700000000,
        timezone: "+0000",
        message: "private reviewed commit metadata",
    }
}
fn store_fixture(
    root: &Path,
    remote: &VerifiedPublicGitSnapshot,
) -> (DatabaseStore, SyncStateStore, u64, u64) {
    let db = DatabaseStore::new(root.join("database"));
    db.save(&Project::new("p", "Private project").unwrap(), None)
        .unwrap();
    let lib = MemoryLibrary::new(root);
    let anchor = provider_copy(&lib, "Anchor.md", b"anchor");
    let selected = provider_copy(&lib, "Docs/Note.md", b"PRIVATE_WRITE_AHEAD_CANARY");
    let store = SyncStateStore::new(root);
    let pending = store
        .prepare_association(&db, "p", anchor, remote, None)
        .unwrap();
    let digest = pending.digest().to_owned();
    let association = store
        .confirm_association(&db, pending, remote, &digest)
        .unwrap();
    (db, store, selected, association.revision())
}
#[test]
fn credential_scope_denial_does_not_arm_or_mutate_journal_or_authorize_replay() {
    use rescue_core::{
        git_authenticated_write_transport::{GitWriteCredentials, GitWriteScope},
        memory_sync_dispatch::{SyncDispatchError, dispatch_authenticated_note_write},
    };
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
    let (db, store, selected, rev) = store_fixture(dir.path(), &remote);
    let draft = store
        .prepare_replacement_draft(&db, "p", rev, &remote, selected, &review())
        .unwrap();
    let digest = draft.digest().to_owned();
    let journaled = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let record = journaled.record().clone();
    let id = record.sequence();
    let revision = record.revision();
    let before = fs::read(dir.path().join(".memory-sync-state.json")).unwrap();
    let scope = GitWriteScope {
        owner: record.owner(),
        repo: record.repo(),
        branch: record.branch(),
        path: "Docs/Note.md",
        reviewed_old_oid: record.old_oid(),
        reviewed_new_oid: record.new_oid(),
        approved_digest: record.plan_digest(),
    };
    // The synthetic credential exactly matches an immutable scope label.
    // Grant validation rejects before arming or entering transport.
    let denied = dispatch_authenticated_note_write(
        &store,
        &db,
        journaled,
        &remote,
        scope,
        GitWriteCredentials::new("fixture", "owner".into()).unwrap(),
    );
    assert!(matches!(
        denied,
        Err(SyncDispatchError::AuthorizationDenied)
    ));
    let after = store.attempts_read_only(&db, "p").unwrap();
    assert_eq!(after[0].status(), SyncAttemptStatus::Planned);
    assert_eq!(after[0].revision(), revision);
    assert_eq!(
        fs::read(dir.path().join(".memory-sync-state.json")).unwrap(),
        before
    );
    assert!(
        store
            .prepare_replacement_draft(&db, "p", rev, &remote, selected, &review())
            .is_err()
    );
    let cancelled = store
        .cancel_planned_attempt(&db, "p", id, revision)
        .unwrap();
    assert_eq!(cancelled.status(), SyncAttemptStatus::NotSent);
    let replay = store
        .prepare_replacement_draft(&db, "p", rev, &remote, selected, &review())
        .unwrap();
    let replay_digest = replay.digest().to_owned();
    assert!(
        store
            .confirm_replacement_attempt(&db, replay, &remote, &replay_digest)
            .is_err()
    );
    let raw = fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
    assert!(!raw.contains("PRIVATE_WRITE_AHEAD_CANARY"));
    assert!(!raw.contains("private reviewed commit metadata"));
    assert!(!raw.contains("Docs/Note.md"));
    assert_eq!(git_text(repo.path(), &["rev-parse", "HEAD"]), old);
    assert!(git(repo.path(), &["status", "--porcelain"], b"").is_empty());
}
