#![cfg(unix)]

use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_remote::parse_advertisement,
    git_write_plan::GitCommitReview,
    memory_library::MemoryLibrary,
    memory_sync_state::{SyncAttemptRecord, SyncStateStore},
};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn remote(owner: &str) -> VerifiedPublicGitSnapshot {
    let ad = include_bytes!("../../rescue-core/tests/fixtures/upload-pack/advertisement.bin");
    let refs = parse_advertisement(ad).unwrap();
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(
            &request,
            include_bytes!("../../rescue-core/tests/fixtures/upload-pack/response.bin"),
        )
        .unwrap(),
    )
    .unwrap();
    VerifiedPublicGitSnapshot::from_local_snapshot(pack, owner, "repo", "main", request.object_id())
        .unwrap()
}
fn ensure_project(root: &Path, id: &str) {
    DatabaseStore::new(root)
        .save(&Project::new(id, "Private project title").unwrap(), None)
        .unwrap();
}
fn create_attempt(root: &Path, project: &str, owner: &str, suffix: &str) -> SyncAttemptRecord {
    let db = DatabaseStore::new(root);
    let store = SyncStateStore::new(root);
    let lib = MemoryLibrary::new(root);
    let root_label = format!("private-vault-{project}");
    let anchor = lib
        .prepare_provider_import(
            "com.example.docs",
            &root_label,
            &format!("anchor-{suffix}"),
            "Anchor.md",
            b"private anchor body",
        )
        .unwrap();
    let anchor = lib.commit_provider_import(anchor).unwrap().0;
    lib.set_project_link(anchor, project, false, true).unwrap();
    let body = format!("private replacement {suffix}\n");
    let replacement = lib
        .prepare_provider_import(
            "com.example.docs",
            &root_label,
            &format!("doc-{suffix}"),
            "Note.md",
            body.as_bytes(),
        )
        .unwrap();
    let replacement = lib.commit_provider_import(replacement).unwrap().0;
    lib.set_project_link(replacement, project, false, true)
        .unwrap();
    let snapshot = remote(owner);
    let expected = store
        .association(&db, project)
        .unwrap()
        .map(|a| a.revision());
    let review = store
        .prepare_association(&db, project, anchor, &snapshot, expected)
        .unwrap();
    let digest = review.digest().to_owned();
    let association = store
        .confirm_association(&db, review, &snapshot, &digest)
        .unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            project,
            association.revision(),
            &snapshot,
            replacement,
            &GitCommitReview {
                author_name: "Private Author",
                author_email: "private@example.invalid",
                unix_seconds: 1234,
                timezone: "+0000",
                message: "private message",
            },
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    let attempt = store
        .confirm_replacement_attempt(&db, draft, &snapshot, &digest)
        .unwrap();
    attempt.record().clone()
}
fn invoke(root: &Path, project: &str, flags: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(root)
        .args(["list-sync-attempts", project])
        .args(flags)
        .output()
        .unwrap()
}
fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn scoped_journal_counts_and_opt_in_details_do_not_reveal_private_labels_or_bodies() {
    let root = tempdir().unwrap();
    let p = root.path();
    ensure_project(p, "first");
    ensure_project(p, "second");
    let first = create_attempt(p, "first", "private-owner-one", "a");
    let db = DatabaseStore::new(p);
    let store = SyncStateStore::new(p);
    let uncertain = store
        .mark_simulated_uncertainty(&db, "first", first.sequence(), first.revision())
        .unwrap();
    let first = store
        .reconcile_local_attempt(
            &db,
            "first",
            first.sequence(),
            uncertain.revision(),
            &remote("private-owner-one"),
        )
        .unwrap();
    let second = create_attempt(p, "second", "private-owner-two", "b");
    let initial = fs::read(p.join(".memory-sync-state.json")).unwrap();
    let database = fs::read(p.join("agent-rescue.sqlite3")).unwrap();
    let summary = success(invoke(p, "first", &[]));
    assert!(summary.contains("Retained attempts: 1"));
    assert!(summary.contains("NotSent: 1"));
    assert!(summary.contains("LocalSnapshotReconciled: 1"));
    assert!(summary.contains("AuthenticatedRefRead: 0"));
    assert!(summary.contains("Historical ref observation NotAttempted: 0"));
    assert!(summary.contains("Historical ref observation none recorded: 1"));
    assert!(summary.contains("does not prove causality or authorize a retry"));
    assert!(
        summary.contains("historical journal, not live remote verification or proof of execution")
    );
    assert!(!summary.contains("Sequence:"));
    assert!(!summary.contains(first.old_oid()));
    let details = success(invoke(p, "first", &["--show-details"]));
    assert!(details.contains(&format!("Sequence: {}", first.sequence())));
    assert!(details.contains(&format!("Revision: {}", first.revision())));
    assert!(details.contains(&format!(
        "Association revision: {}",
        first.association_revision()
    )));
    assert!(details.contains("Status: NotSent"));
    assert!(details.contains("Evidence: LocalSnapshotReconciled"));
    assert!(details.contains("Historical ref observation: none recorded"));
    assert!(details.contains(&format!(
        "Historical observed tip: {}",
        first.observed_tip().unwrap()
    )));
    assert!(!details.contains(&format!("Sequence: {}", second.sequence())));
    for forbidden in [
        "Private project title",
        "private-owner-one",
        "private-owner-two",
        "Note.md",
        "Anchor.md",
        "private-vault",
        "private replacement",
        "private anchor",
        "Private Author",
        "private@example.invalid",
        "private message",
    ] {
        assert!(!summary.contains(forbidden));
        assert!(!details.contains(forbidden));
    }
    let other = success(invoke(p, "second", &["--show-details"]));
    assert!(other.contains(&format!("Sequence: {}", second.sequence())));
    assert!(other.contains("Status: Planned"));
    assert!(other.contains("Historical observed tip: none"));
    assert!(!other.contains(&format!("Sequence: {}", first.sequence())));
    assert_eq!(
        fs::read(p.join(".memory-sync-state.json")).unwrap(),
        initial
    );
    assert_eq!(fs::read(p.join("agent-rescue.sqlite3")).unwrap(), database);
}

#[test]
fn empty_or_invalid_scope_does_not_initialize_state_key_or_migrate_database() {
    let root = tempdir().unwrap();
    let p = root.path();
    ensure_project(p, "empty");
    let database = fs::read(p.join("agent-rescue.sqlite3")).unwrap();
    let summary = success(invoke(p, "empty", &[]));
    assert!(summary.contains("Retained attempts: 0"));
    assert!(!p.join(".memory-sync-state.json").exists());
    assert!(!p.join(".memory-sync-key").exists());
    assert_eq!(fs::read(p.join("agent-rescue.sqlite3")).unwrap(), database);
    for (project, opts) in [
        ("missing", &[][..]),
        ("empty", &["--unexpected"][..]),
        ("../x", &[][..]),
    ] {
        let output = invoke(p, project, opts);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    assert!(!p.join(".memory-sync-state.json").exists());
    assert!(!p.join(".memory-sync-key").exists());
    assert_eq!(fs::read(p.join("agent-rescue.sqlite3")).unwrap(), database);
}

#[test]
fn tampered_journal_is_not_reported_as_empty_or_successful() {
    let root = tempdir().unwrap();
    let p = root.path();
    ensure_project(p, "project");
    create_attempt(p, "project", "owner", "a");
    let path = p.join(".memory-sync-state.json");
    let mut body = fs::read(&path).unwrap();
    body[20] ^= 1;
    fs::write(&path, &body).unwrap();
    let out = invoke(p, "project", &["--show-details"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(fs::read(&path).unwrap(), body);
}

#[test]
fn count_summary_remains_complete_when_detail_preview_is_bounded() {
    let root = tempdir().unwrap();
    let p = root.path();
    ensure_project(p, "project");
    let db = DatabaseStore::new(p);
    let store = SyncStateStore::new(p);
    let lib = MemoryLibrary::new(p);
    let add = |doc: &str, path: &str, body: &[u8]| {
        let review = lib
            .prepare_provider_import("com.example.docs", "opaque-root", doc, path, body)
            .unwrap();
        let id = lib.commit_provider_import(review).unwrap().0;
        lib.set_project_link(id, "project", false, true).unwrap();
        id
    };
    let anchor = add("anchor", "Anchor.md", b"secret anchor");
    let replacement = add("doc", "Note.md", b"private body");
    let snapshot = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &snapshot, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let association = store
        .confirm_association(&db, review, &snapshot, &digest)
        .unwrap();
    for index in 0..21 {
        let draft = store
            .prepare_replacement_draft(
                &db,
                "project",
                association.revision(),
                &snapshot,
                replacement,
                &GitCommitReview {
                    author_name: "Fixture",
                    author_email: "private@example.invalid",
                    unix_seconds: 1234 + index,
                    timezone: "+0000",
                    message: "private review",
                },
            )
            .unwrap();
        let digest = draft.digest().to_owned();
        let attempt = store
            .confirm_replacement_attempt(&db, draft, &snapshot, &digest)
            .unwrap();
        let rec = attempt.record();
        store
            .cancel_planned_attempt(&db, "project", rec.sequence(), rec.revision())
            .unwrap();
    }
    let text = success(invoke(p, "project", &["--show-details"]));
    assert!(text.contains("Retained attempts: 21"));
    assert!(text.contains("NotSent: 21"));
    assert_eq!(
        text.lines()
            .filter(|line| line.starts_with("Sequence:"))
            .count(),
        20
    );
    assert!(text.lines().any(|line| line == "Sequence: 21"));
    assert!(!text.lines().any(|line| line == "Sequence: 1"));
    assert!(text.contains("1 additional attempt records not displayed"));
    assert!(!text.contains("private body"));
}

#[test]
fn missing_database_and_existing_sidecar_never_initialize_or_claim_a_journal() {
    let root = tempdir().unwrap();
    let p = root.path();
    let out = invoke(p, "project", &[]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(!p.join("agent-rescue.sqlite3").exists());
    assert!(!p.join(".memory-sync-key").exists());
    ensure_project(p, "project");
    let path = p.join("agent-rescue.sqlite3-journal");
    fs::write(&path, b"fixture sidecar").unwrap();
    let before = fs::read(p.join("agent-rescue.sqlite3")).unwrap();
    let out = invoke(p, "project", &[]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("sidecar present"));
    assert_eq!(fs::read(&path).unwrap(), b"fixture sidecar");
    assert_eq!(fs::read(p.join("agent-rescue.sqlite3")).unwrap(), before);
    assert!(!p.join(".memory-sync-key").exists());
}
