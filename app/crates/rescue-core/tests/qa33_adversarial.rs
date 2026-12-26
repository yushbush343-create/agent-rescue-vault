//! Independent regression fixtures for exact offline Git write-plan scopes.
//! Only temporary Git repositories; no real tokens, remote calls or writes.
use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_write_plan::{
        GitCommitReview, GitNoteWriteSelection, GitWriteLease, GitWriteObjectKind,
        prepare_git_note_write_plan,
    },
    memory_library::MemoryLibrary,
    memory_sync_state::{SyncNoteChangeKind, SyncPlanSelection, SyncStateStore},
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
fn tree_entry_oid(raw: &[u8], wanted: &str) -> String {
    let mut offset = 0;
    while offset < raw.len() {
        let space = offset + raw[offset..].iter().position(|b| *b == b' ').unwrap();
        let end = space + 1 + raw[space + 1..].iter().position(|b| *b == 0).unwrap();
        let oid = &raw[end + 1..end + 21];
        if &raw[space + 1..end] == wanted.as_bytes() {
            return gix_hash::ObjectId::try_from(oid).unwrap().to_string();
        }
        offset = end + 21;
    }
    panic!("fixture entry missing");
}
fn reviewed_commit() -> GitCommitReview<'static> {
    GitCommitReview {
        author_name: "Fixture Writer",
        author_email: "fixture@example.invalid",
        unix_seconds: 1700000000,
        timezone: "+0000",
        message: "PRIVATE_COMMIT_MESSAGE_CANARY",
    }
}

#[test]
fn write_plan_rewrites_one_shared_subtree_alias_and_keeps_other_paths_and_objects_unchanged() {
    let (dir, ad, response) = fixture();
    let repo = dir.path();
    let pack = pack(&ad, &response);
    let tip = git_text(repo, &["rev-parse", "HEAD"]);
    let blob = git_text(repo, &["rev-parse", "HEAD:Docs/Note.md"]);
    let root = git_text(repo, &["rev-parse", "HEAD^{tree}"]);
    let docs = git_text(repo, &["rev-parse", "HEAD:Docs"]);
    let mirror = git_text(repo, &["rev-parse", "HEAD:Mirror"]);
    assert_eq!(docs, mirror); // Actual content-addressed DAG shared tree.
    let index = fs::read(repo.join(".git/index")).unwrap();
    let original = pack.get(&root).unwrap().as_bytes().to_vec();
    let selected = GitNoteWriteSelection {
        owner: "owner",
        repo: "repo",
        branch: "main",
        reviewed_old_commit: &tip,
        path: "Docs/Note.md",
        reviewed_old_blob: &blob,
    };
    let replacement = "PRIVATE_REPLACEMENT_CANARY\r\n";
    let plan =
        prepare_git_note_write_plan(&pack, selected, replacement, reviewed_commit()).unwrap();
    let alternative = prepare_git_note_write_plan(
        &pack,
        GitNoteWriteSelection {
            path: "Mirror/Note.md",
            ..selected
        },
        replacement,
        reviewed_commit(),
    )
    .unwrap();
    assert_ne!(plan.digest(), alternative.digest());
    assert_ne!(plan.intent().new_oid(), alternative.intent().new_oid());
    let digest = plan.digest().to_owned();
    let wrong = GitWriteLease {
        owner: "Owner",
        repo: "repo",
        branch: "main",
        observed_tip: &tip,
    };
    let other_digest = alternative.digest().to_owned();
    assert!(alternative.confirm(&other_digest, wrong).is_err());
    for wrong_path in [
        "docs/Note.md",
        "Docs/note.md",
        "Docs/../Mirror/Note.md",
        "Top.md",
    ] {
        assert!(
            prepare_git_note_write_plan(
                &pack,
                GitNoteWriteSelection {
                    path: wrong_path,
                    ..selected
                },
                replacement,
                reviewed_commit()
            )
            .is_err()
        );
    }
    let lease = GitWriteLease {
        owner: "owner",
        repo: "repo",
        branch: "main",
        observed_tip: &tip,
    };
    let approved = plan.confirm(&digest, lease).unwrap();
    let root_object = approved
        .objects()
        .iter()
        .find(|o| o.object_id() == approved.root_after())
        .unwrap();
    assert_eq!(root_object.kind(), GitWriteObjectKind::Tree);
    let new_root = root_object.as_bytes();
    assert_ne!(tree_entry_oid(new_root, "Docs"), docs);
    assert_eq!(tree_entry_oid(new_root, "Mirror"), mirror);
    assert_eq!(
        tree_entry_oid(new_root, "Top.md"),
        tree_entry_oid(&original, "Top.md")
    );
    assert_eq!(pack.get(&root).unwrap().as_bytes(), original);
    // Validate each generated canonical Git identity independently, without
    // installing objects in the repository or moving a ref.
    for object in approved.objects() {
        let oid = git(
            repo,
            &["hash-object", "-t", object.kind().as_str(), "--stdin"],
            object.as_bytes(),
        );
        assert_eq!(
            std::str::from_utf8(&oid).unwrap().trim(),
            object.object_id()
        );
    }
    let metadata = serde_json::to_string(approved.intent()).unwrap();
    for private in [
        "PRIVATE_REPLACEMENT_CANARY",
        "PRIVATE_COMMIT_MESSAGE_CANARY",
        "PRIVATE_UNSELECTED_CANARY",
        "fixture@example.invalid",
    ] {
        assert!(!metadata.contains(private));
    }
    assert!(
        !approved.intent().force() && !approved.intent().delete() && !approved.intent().create()
    );
    assert_eq!(git_text(repo, &["rev-parse", "HEAD"]), tip);
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(repo.join("Docs/Note.md")).unwrap(), b"same note\n");
    assert_eq!(
        fs::read(repo.join("Mirror/Note.md")).unwrap(),
        b"same note\n"
    );
    assert!(git(repo, &["status", "--porcelain"], b"").is_empty());
}

fn provider_copy(lib: &MemoryLibrary, path: &str, body: &[u8]) -> u64 {
    let review = lib
        .prepare_provider_import("fixture.docs", "opaque-root", path, path, body)
        .unwrap();
    let id = lib.commit_provider_import(review).unwrap().0;
    lib.set_project_link(id, "p", false, true).unwrap();
    id
}

#[test]
fn exact_case_sync_observation_never_infers_cross_case_copy_or_reusable_write_authority() {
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
    let lower = provider_copy(&lib, "Docs/note.md", b"PRIVATE_LOWER_CASE_CANARY");
    let state = SyncStateStore::new(dir.path());
    let review = state
        .prepare_association(&db, "p", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let association = state
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let selections = [
        SyncPlanSelection::RemotePath("Docs/Note.md".into()),
        SyncPlanSelection::LocalCopy(lower),
    ];
    let pending = state
        .prepare_comparison_plan(&db, "p", association.revision(), &remote, &selections)
        .unwrap();
    assert_eq!(
        pending.comparisons()[0].kind(),
        SyncNoteChangeKind::RemoteSnapshotOnly
    );
    assert_eq!(
        pending.comparisons()[1].kind(),
        SyncNoteChangeKind::LocalCopyOnly
    );
    assert!(!pending.as_str().contains("PRIVATE_LOWER_CASE_CANARY"));
    let old_digest = pending.digest().to_owned();
    let exact = provider_copy(&lib, "Docs/Note.md", b"same note\n");
    assert!(
        state
            .confirm_plan(&db, pending, &remote, &old_digest)
            .is_err()
    );
    let fresh = state
        .prepare_comparison_plan(&db, "p", association.revision(), &remote, &selections)
        .unwrap();
    assert_eq!(
        fresh.comparisons()[0].kind(),
        SyncNoteChangeKind::UnknownLocalUnselected
    );
    assert_eq!(fresh.comparisons()[0].local_note_id(), None);
    assert!(
        state
            .prepare_comparison_plan(
                &db,
                "p",
                association.revision(),
                &remote,
                &[
                    SyncPlanSelection::RemotePath("Docs/Note.md".into()),
                    SyncPlanSelection::LocalCopy(exact)
                ]
            )
            .is_err()
    );
    let digest = fresh.digest().to_owned();
    let receipt = state.confirm_plan(&db, fresh, &remote, &digest).unwrap();
    assert_eq!(
        receipt
            .comparison_counts()
            .unwrap()
            .unknown_local_unselected,
        1
    );
    assert_eq!(receipt.note_ids(), &[lower]);
    let saved = fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
    for forbidden in [
        "PRIVATE_LOWER_CASE_CANARY",
        "Docs/note.md",
        "Docs/Note.md",
        "opaque-root",
        "fixture.docs",
    ] {
        assert!(!saved.contains(forbidden));
    }
}
