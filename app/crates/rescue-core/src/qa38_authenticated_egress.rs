//! Independent QA29 egress regression. Authenticated artifacts come only from
//! the private mock transport's actual fetch/review/confirm fixture.
use crate::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    git_authenticated_transport::fixture_approved_authenticated_note,
    git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_write_plan::GitCommitReview,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_library::MemoryLibrary,
    memory_note_export::review_private_note_export,
    memory_reconciliation::{PrivateObservation, PrivateReconciliationReview},
    memory_sync_state::{SyncPlanSelection, SyncStateStore},
};
use std::fs;

fn project(db: &DatabaseStore) -> Project {
    let mut p = Project::new("proj", "Private Project").unwrap();
    p.add_task("task", "Private Task").unwrap();
    p.register_agent(
        "agent",
        "Private Agent",
        AgentRole::Developer,
        AgentKind::Simulated,
    )
    .unwrap();
    p.assign("task", "agent").unwrap();
    db.save(&p, None).unwrap()
}

fn import(lib: &MemoryLibrary) -> u64 {
    let approved = fixture_approved_authenticated_note();
    let review = lib.prepare_authenticated_git_import(approved).unwrap();
    let digest = review.digest().to_owned();
    lib.import_approved_authenticated_git_note(review, &digest)
        .unwrap()
        .0
}

fn deny<T>(result: crate::Result<T>, private: &[&str]) {
    let err = match result {
        Ok(_) => panic!("restricted operation yielded an artifact"),
        Err(err) => err.to_string(),
    };
    for marker in private {
        assert!(!err.contains(marker), "private data leaked into denial");
    }
}

#[test]
fn restricted_copy_denies_mixed_context_export_sync_and_association_without_receipt_or_body_leak() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    let p = project(&db);
    let lib = MemoryLibrary::new(dir.path());
    let auth = import(&lib);
    let note = lib.get(auth).unwrap();
    let origin = note.authenticated_git_source().unwrap();
    let body = &note.body;
    let label = origin.path();
    let private = [
        body.as_str(),
        origin.owner(),
        origin.repo(),
        label,
        "fixture-only-not-a-real-token",
        "fixture-user",
    ];
    assert!(note.project_ids.is_empty());
    assert!(!note.provider_verified());
    assert!(note.git_source().is_none());
    // A separately imported control copy remains independently exportable.
    let manual = lib
        .import_at_path(b"MANUAL_CONTROL_BODY", Some("Manual.md"))
        .unwrap()
        .0;
    lib.set_project_link(manual, p.id(), false, true).unwrap();
    let anchor = lib
        .commit_provider_import(
            lib.prepare_provider_import(
                "fixture.docs",
                "root",
                "doc",
                "Anchor.md",
                b"provider control",
            )
            .unwrap(),
        )
        .unwrap()
        .0;
    lib.set_project_link(anchor, p.id(), false, true).unwrap();
    let library_state = dir.path().join(".memory-library.json");
    let before = fs::read(&library_state).unwrap();
    deny(lib.set_project_link(auth, p.id(), false, true), &private);
    deny(lib.set_project_link(auth, "other", false, true), &private);
    deny(review_private_note_export(&lib, auth), &private);
    for ids in [vec![auth], vec![manual, auth]] {
        deny(
            ContextPreview::prepare_with_database(&db, &p, &lib, "task", "agent", &ids),
            &private,
        );
    }
    deny(
        PrivateReconciliationReview::prepare(
            &lib,
            p.id(),
            "vault",
            label,
            [
                PrivateObservation::Copy(auth),
                PrivateObservation::KnownAbsent("base".into()),
                PrivateObservation::KnownAbsent("other".into()),
            ],
        ),
        &private,
    );
    let request = prepare_shallow_branch_fetch(
        include_bytes!("../tests/fixtures/upload-pack/shallow-advertisement.bin"),
        origin.branch(),
    )
    .unwrap();
    let envelope = verify_fetch_envelope(
        &request,
        include_bytes!("../tests/fixtures/upload-pack/shallow-response.bin"),
    )
    .unwrap();
    let pack = decode_fetch_pack(&request, &envelope).unwrap();
    let remote = VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        origin.owner(),
        origin.repo(),
        origin.branch(),
        origin.commit_id(),
    )
    .unwrap();
    let sync = SyncStateStore::new(dir.path());
    // Same path, blob, bytes and remote labels do not make authenticated
    // local storage a provider anchor or an authority for sync.
    deny(
        sync.prepare_association(&db, p.id(), auth, &remote, None),
        &private,
    );
    assert!(!dir.path().join(".memory-sync-state.json").exists());
    let review = sync
        .prepare_association(&db, p.id(), anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let association = sync
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let state_path = dir.path().join(".memory-sync-state.json");
    let state_before = fs::read(&state_path).unwrap();
    deny(
        sync.prepare_comparison_plan(
            &db,
            p.id(),
            association.revision(),
            &remote,
            &[SyncPlanSelection::LocalCopy(auth)],
        ),
        &private,
    );
    deny(
        sync.prepare_comparison_plan(
            &db,
            p.id(),
            association.revision(),
            &remote,
            &[
                SyncPlanSelection::LocalCopy(anchor),
                SyncPlanSelection::LocalCopy(auth),
            ],
        ),
        &private,
    );
    deny(
        sync.prepare_replacement_draft(
            &db,
            p.id(),
            association.revision(),
            &remote,
            auth,
            &GitCommitReview {
                author_name: "Fixture",
                author_email: "fixture@example.invalid",
                unix_seconds: 1700000000,
                timezone: "+0000",
                message: "fixture",
            },
        ),
        &private,
    );
    assert_eq!(fs::read(&state_path).unwrap(), state_before);
    assert_eq!(fs::read(&library_state).unwrap(), before);
    let receipts = ContextReceiptStore::new(dir.path());
    assert!(receipts.list_for_task(p.id(), "task").unwrap().is_empty());
    assert!(!dir.path().join(".context-preparations.json").exists());
    // Neither an authenticated denial nor presence of a valid auth copy
    // breaks the ordinary control path.
    let review = review_private_note_export(&lib, manual).unwrap();
    let digest = review.digest().to_owned();
    assert_eq!(
        review.confirm(&lib, manual, &digest).unwrap().body(),
        "MANUAL_CONTROL_BODY"
    );
    let preview =
        ContextPreview::prepare_with_database(&db, &p, &lib, "task", "agent", &[manual]).unwrap();
    let (package, receipt) = receipts
        .confirm_and_record_with_database(&preview, preview.digest(), &db)
        .unwrap();
    assert_eq!(receipt.note_ids(), &[manual]);
    assert!(package.as_str().contains("MANUAL_CONTROL_BODY"));
    let raw = fs::read_to_string(dir.path().join(".context-preparations.json")).unwrap();
    for marker in private {
        assert!(!raw.contains(marker));
    }
    assert!(!raw.contains("MANUAL_CONTROL_BODY"));
    // Association metadata deliberately names the user's independently
    // reviewed local snapshot; auth-only body/token/user are not retained there.
    let raw = fs::read_to_string(state_path).unwrap();
    for marker in [
        body.as_str(),
        "fixture-only-not-a-real-token",
        "fixture-user",
    ] {
        assert!(!raw.contains(marker));
    }
    assert!(lib.get(auth).unwrap().authenticated_git_source().is_some());
    lib.remove(auth).unwrap();
    assert!(lib.get(auth).is_err());
    assert!(lib.get(manual).is_ok());
}

#[test]
fn malformed_auth_project_link_invalidates_existing_context_and_export_reviews_without_overwriting()
{
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    let p = project(&db);
    let lib = MemoryLibrary::new(dir.path());
    let auth = import(&lib);
    let note = lib.get(auth).unwrap();
    let origin = note.authenticated_git_source().unwrap();
    let private = [
        note.body.as_str(),
        origin.owner(),
        origin.repo(),
        origin.path(),
    ];
    let manual = lib.import(b"MANUAL_CONTROL_BODY").unwrap().0;
    lib.set_project_link(manual, p.id(), false, true).unwrap();
    let preview =
        ContextPreview::prepare_with_database(&db, &p, &lib, "task", "agent", &[manual]).unwrap();
    let export = review_private_note_export(&lib, manual).unwrap();
    let export_digest = export.digest().to_owned();
    let path = dir.path().join(".memory-library.json");
    let original = fs::read(&path).unwrap();
    let mut corrupted: serde_json::Value = serde_json::from_slice(&original).unwrap();
    // Do not forge an authenticated note: start from a genuine persisted
    // fixture and then simulate an illegal on-disk project association.
    let entry = corrupted["notes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|v| v["id"].as_u64() == Some(auth))
        .unwrap();
    entry["project_ids"] = serde_json::json!([p.id()]);
    let bytes = serde_json::to_vec(&corrupted).unwrap();
    fs::write(&path, &bytes).unwrap();
    let receipt = ContextReceiptStore::new(dir.path());
    deny(
        receipt.confirm_and_record_with_database(&preview, preview.digest(), &db),
        &private,
    );
    deny(export.confirm(&lib, manual, &export_digest), &private);
    deny(
        ContextPreview::prepare_with_database(&db, &p, &lib, "task", "agent", &[auth]),
        &private,
    );
    assert!(receipt.list_for_task(p.id(), "task").unwrap().is_empty());
    assert!(!dir.path().join(".context-preparations.json").exists());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, original).unwrap();
    assert!(lib.get(auth).unwrap().project_ids.is_empty());
    assert!(lib.get(auth).unwrap().authenticated_git_source().is_some());
}

#[cfg(unix)]
#[test]
fn unsafe_authenticated_storage_never_reuses_ordinary_receipt_or_export_approval() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    let p = project(&db);
    let lib = MemoryLibrary::new(dir.path());
    let auth = import(&lib);
    let note = lib.get(auth).unwrap();
    let origin = note.authenticated_git_source().unwrap();
    let private = [
        note.body.as_str(),
        origin.owner(),
        origin.repo(),
        origin.path(),
    ];
    let manual = lib.import(b"MANUAL_CONTROL_BODY").unwrap().0;
    lib.set_project_link(manual, p.id(), false, true).unwrap();
    let receipts = ContextReceiptStore::new(dir.path());
    let preview =
        ContextPreview::prepare_with_database(&db, &p, &lib, "task", "agent", &[manual]).unwrap();
    let (_, initial) = receipts
        .confirm_and_record_with_database(&preview, preview.digest(), &db)
        .unwrap();
    let receipt_path = dir.path().join(".context-preparations.json");
    let receipt_before = fs::read(&receipt_path).unwrap();
    let original_library = fs::read(dir.path().join(".memory-library.json")).unwrap();

    // Both the sealed evidence key and the restricted-containing snapshot
    // must retain private permissions. Historical receipts cannot bypass a
    // fresh validated read, even for an ordinary copy with unchanged bytes.
    for leaf in [".memory-library.json", ".memory-git-key"] {
        let path = dir.path().join(leaf);
        let export = review_private_note_export(&lib, manual).unwrap();
        let digest = export.digest().to_owned();
        let before = fs::read(&path).unwrap();
        let original_mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(original_mode & 0o077, 0);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        deny(
            receipts.confirm_and_record_with_database(&preview, preview.digest(), &db),
            &private,
        );
        deny(export.confirm(&lib, manual, &digest), &private);
        deny(lib.remove(auth), &private);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read(&receipt_path).unwrap(), receipt_before);
        // Metadata history is historical only; reading it is not approval.
        assert_eq!(receipts.list_for_task(p.id(), "task").unwrap().len(), 1);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(original_mode)).unwrap();
        assert!(lib.get(auth).unwrap().authenticated_git_source().is_some());
        let (_, restored) = receipts
            .confirm_and_record_with_database(&preview, preview.digest(), &db)
            .unwrap();
        assert_eq!(restored.sequence(), initial.sequence());
        assert_eq!(fs::read(&receipt_path).unwrap(), receipt_before);
    }
    assert_eq!(
        fs::read(dir.path().join(".memory-library.json")).unwrap(),
        original_library
    );
}
