#![cfg(feature = "authenticated-git")]
//! Independent write-ahead and reconciliation boundary regressions.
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
fn exact_write_ahead_scope_survives_reopen_and_does_not_accept_local_evidence() {
    use rescue_core::git_authenticated_transport::{
        GitAuthError, GitReadCredentials, authorize_github_write_reconciliation,
    };
    use rescue_core::git_authenticated_write_transport::GitWriteScope;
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
    let planned = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let seq = planned.record().sequence();
    let initial = planned.record().revision();
    assert!(
        store
            .begin_authenticated_reconciliation(&db, "p", seq, initial, "Docs/Note.md")
            .is_err()
    );
    // The original one-shot plan arms only after rechecking all prior
    // associations and copy identities; arming alone never performs a write.
    let armed = store
        .begin_authenticated_attempt(&db, planned, &remote)
        .unwrap();
    let armed_rev = armed.record().revision();
    let new = armed.record().new_oid().to_owned();
    let digest = armed.record().plan_digest().to_owned();
    drop(armed);
    let reopened = SyncStateStore::new(dir.path());
    let persisted = reopened.attempts_read_only(&db, "p").unwrap();
    assert_eq!(persisted[0].status(), SyncAttemptStatus::Uncertain);
    assert_eq!(
        persisted[0].evidence(),
        SyncAttemptEvidence::AuthenticatedTransport
    );
    assert!(persisted[0].observed_tip().is_none());
    assert!(
        reopened
            .cancel_planned_attempt(&db, "p", seq, armed_rev)
            .is_err()
    );
    assert!(
        reopened
            .reconcile_local_attempt(&db, "p", seq, armed_rev, &remote)
            .is_err()
    );
    assert!(
        reopened
            .begin_authenticated_reconciliation(&db, "p", seq, initial, "Docs/Note.md")
            .is_err()
    );
    // All aliases have equal old blob contents; no alternative exact path may
    // satisfy the keyed path binding, even with the same local old tip.
    for path in [
        "Mirror/Note.md",
        "Docs/note.md",
        "Docs/./Note.md",
        "Docs//Note.md",
    ] {
        assert!(
            reopened
                .begin_authenticated_reconciliation(&db, "p", seq, armed_rev, path)
                .is_err()
        );
    }
    let other = tempfile::tempdir().unwrap();
    let (other_db, other_store, _, _) = store_fixture(other.path(), &remote);
    assert!(
        reopened
            .begin_authenticated_reconciliation(&other_db, "p", seq, armed_rev, "Docs/Note.md")
            .is_err()
    );
    assert!(
        other_store
            .begin_authenticated_reconciliation(&db, "p", seq, armed_rev, "Docs/Note.md")
            .is_err()
    );
    let ticket = reopened
        .begin_authenticated_reconciliation(&db, "p", seq, armed_rev, "Docs/Note.md")
        .unwrap();
    let scope = ticket.read_scope();
    assert_eq!(scope.path, "Docs/Note.md");
    assert_eq!(scope.reviewed_old_oid, old);
    assert_eq!(scope.reviewed_new_oid, new);
    assert_eq!(scope.approved_digest, digest);
    let token = "fixture_only_reconciliation_secret";
    for invalid in [
        GitWriteScope {
            owner: token,
            ..scope
        },
        GitWriteScope {
            path: "Docs/fixture_only_reconciliation_secret.md",
            ..scope
        },
        GitWriteScope {
            reviewed_new_oid: scope.reviewed_old_oid,
            ..scope
        },
        GitWriteScope {
            approved_digest: "fake",
            ..scope
        },
        GitWriteScope {
            branch: "main/ghp_fixture",
            ..scope
        },
    ] {
        let grant = authorize_github_write_reconciliation(
            invalid,
            GitReadCredentials::new("fixture", token.into()).unwrap(),
        );
        match grant {
            Err(e) => {
                assert_eq!(e, GitAuthError::InvalidScope);
                assert!(!e.to_string().contains(token));
            }
            Ok(_) => panic!("invalid scope accepted"),
        }
    }
    // Dropping a read-only grant or ticket does not manufacture an outcome.
    let grant = authorize_github_write_reconciliation(
        scope,
        GitReadCredentials::new("fixture", token.into()).unwrap(),
    )
    .unwrap();
    drop(grant);
    drop(ticket);
    let after = reopened.attempts_read_only(&db, "p").unwrap();
    assert_eq!(after[0].revision(), armed_rev);
    assert_eq!(after[0].status(), SyncAttemptStatus::Uncertain);
    let raw = fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
    for value in [
        "PRIVATE_WRITE_AHEAD_CANARY",
        "Docs/Note.md",
        "private reviewed commit metadata",
        token,
    ] {
        assert!(!raw.contains(value));
    }
    assert_eq!(git_text(repo.path(), &["rev-parse", "HEAD"]), old);
    assert!(git(repo.path(), &["status", "--porcelain"], b"").is_empty());
}

#[test]
fn cancelled_or_foreign_planned_handle_cannot_arm_and_fresh_history_read_does_not_initialize_state()
{
    let (_repo, ad, response) = fixture();
    let old = pack(&ad, &response).wanted_commit().to_owned();
    let remote = VerifiedPublicGitSnapshot::from_local_snapshot(
        pack(&ad, &response),
        "owner",
        "repo",
        "main",
        &old,
    )
    .unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let (db, store, selected, rev) = store_fixture(first.path(), &remote);
    let (other_db, other_store, other_selected, other_rev) = store_fixture(second.path(), &remote);
    let create = |store: &SyncStateStore, db: &DatabaseStore, selected, rev| {
        let draft = store
            .prepare_replacement_draft(db, "p", rev, &remote, selected, &review())
            .unwrap();
        let digest = draft.digest().to_owned();
        store
            .confirm_replacement_attempt(db, draft, &remote, &digest)
            .unwrap()
    };
    let pending = create(&store, &db, selected, rev);
    let other_pending = create(&other_store, &other_db, other_selected, other_rev);
    let seq = pending.record().sequence();
    let revision = pending.record().revision();
    assert_eq!(seq, other_pending.record().sequence());
    assert_eq!(
        pending.record().plan_digest(),
        other_pending.record().plan_digest()
    );
    assert_ne!(
        pending.record().draft_digest(),
        other_pending.record().draft_digest()
    );
    assert!(
        other_store
            .begin_authenticated_attempt(&other_db, pending, &remote)
            .is_err()
    );
    assert_eq!(
        store.attempts_read_only(&db, "p").unwrap()[0].status(),
        SyncAttemptStatus::Planned
    );
    assert_eq!(
        other_store.attempts_read_only(&other_db, "p").unwrap()[0].status(),
        SyncAttemptStatus::Planned
    );
    other_store
        .cancel_planned_attempt(&other_db, "p", seq, revision)
        .unwrap();
    assert!(
        other_store
            .begin_authenticated_attempt(&other_db, other_pending, &remote)
            .is_err()
    );
    assert_eq!(
        other_store.attempts_read_only(&other_db, "p").unwrap()[0].status(),
        SyncAttemptStatus::NotSent
    );
    let fresh = tempfile::tempdir().unwrap();
    let fresh_db = DatabaseStore::new(fresh.path().join("database"));
    fresh_db
        .save(&Project::new("p", "Fresh").unwrap(), None)
        .unwrap();
    let fresh_store = SyncStateStore::new(fresh.path());
    assert!(
        fresh_store
            .attempts_read_only(&fresh_db, "p")
            .unwrap()
            .is_empty()
    );
    assert!(!fresh.path().join(".memory-sync-state.json").exists());
    assert!(!fresh.path().join(".memory-sync-key").exists());
}
