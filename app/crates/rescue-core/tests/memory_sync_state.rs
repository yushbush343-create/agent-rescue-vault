use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_remote::parse_advertisement,
    memory_library::MemoryLibrary,
    memory_sync_state::SyncStateStore,
};
fn remote(owner: &str) -> VerifiedPublicGitSnapshot {
    let refs =
        parse_advertisement(include_bytes!("fixtures/upload-pack/advertisement.bin")).unwrap();
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(
            &request,
            include_bytes!("fixtures/upload-pack/response.bin"),
        )
        .unwrap(),
    )
    .unwrap();
    VerifiedPublicGitSnapshot::from_local_snapshot(pack, owner, "repo", "main", request.object_id())
        .unwrap()
}
fn fixture() -> (tempfile::TempDir, u64, u64, u64) {
    let dir = tempfile::tempdir().unwrap();
    DatabaseStore::new(dir.path())
        .save(&Project::new("project", "Private Project").unwrap(), None)
        .unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let add = |root, path, body: &[u8]| {
        let review = lib
            .prepare_provider_import("com.example.docs", root, path, path, body)
            .unwrap();
        let id = lib.commit_provider_import(review).unwrap().0;
        lib.set_project_link(id, "project", false, true).unwrap();
        id
    };
    let anchor = add("opaque-root", "Anchor.md", b"private anchor");
    let selected = add("opaque-root", "Notes.md", b"private contents");
    let other = add("other-root", "Other.md", b"other private");
    (dir, anchor, selected, other)
}
#[test]
fn reviewed_association_and_plan_persist_metadata_only_without_upload() {
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    assert!(store.association(&db, "project").unwrap().is_none());
    let digest = review.digest().to_owned();
    let association = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let revision = association.revision();
    assert_eq!(association.anchor_note_id(), anchor);
    assert!(!association.remote().is_public_fetch());
    let reopened = SyncStateStore::new(dir.path());
    assert_eq!(
        reopened
            .association(&db, "project")
            .unwrap()
            .unwrap()
            .revision(),
        revision
    );
    let plan = reopened
        .prepare_plan(&db, "project", revision, &remote, &[selected])
        .unwrap();
    assert!(reopened.receipts(&db, "project").unwrap().is_empty());
    let digest = plan.digest().to_owned();
    let receipt = reopened.confirm_plan(&db, plan, &remote, &digest).unwrap();
    assert_eq!(receipt.note_ids(), &[selected]);
    assert_eq!(receipt.association_revision(), revision);
    assert_eq!(receipt.remote_commit(), remote.source().commit_id());
    assert_eq!(
        SyncStateStore::new(dir.path())
            .receipts(&db, "project")
            .unwrap()
            .len(),
        1
    );
    let disk = std::fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
    for forbidden in [
        "private anchor",
        "private contents",
        "opaque-root",
        "com.example.docs",
        "Private Project",
    ] {
        assert!(!disk.contains(forbidden));
    }
    assert!(disk.contains("local_plan_only"));
}
#[test]
fn stale_association_wrong_project_remote_root_and_selection_are_refused() {
    let (dir, anchor, selected, other) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let remote = remote("owner");
    assert!(
        store
            .prepare_association(&db, "wrong", anchor, &remote, None)
            .is_err()
    );
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let wrong_remote = super_remote();
    assert!(
        store
            .prepare_plan(&db, "project", assoc.revision(), &wrong_remote, &[selected])
            .is_err()
    );
    assert!(
        store
            .prepare_plan(&db, "project", assoc.revision(), &remote, &[other])
            .is_err()
    );
    assert!(
        store
            .prepare_plan(
                &db,
                "project",
                assoc.revision(),
                &remote,
                &[selected, selected]
            )
            .is_err()
    );
    let review = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let digest = review.digest().to_owned();
    MemoryLibrary::new(dir.path())
        .set_project_link(selected, "project", true, false)
        .unwrap();
    assert!(store.confirm_plan(&db, review, &remote, &digest).is_err());
    assert!(store.receipts(&db, "project").unwrap().is_empty());
}
fn super_remote() -> VerifiedPublicGitSnapshot {
    remote("other-owner")
}
#[test]
fn review_does_not_cross_identical_database_and_corrupt_receipt_mac_fails_closed() {
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let other = tempfile::tempdir().unwrap();
    let another = DatabaseStore::new(other.path());
    another
        .save(&Project::new("project", "Private Project").unwrap(), None)
        .unwrap();
    let store = SyncStateStore::new(dir.path());
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    assert!(
        store
            .confirm_association(&another, review, &remote, &digest)
            .is_err()
    );
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    assert!(store.association(&another, "project").is_err());
    let review = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let digest = review.digest().to_owned();
    store.confirm_plan(&db, review, &remote, &digest).unwrap();
    let path = dir.path().join(".memory-sync-state.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["snapshot"]["receipts"][0]["remote_commit"] = "a".repeat(40).into();
    let tampered = serde_json::to_vec(&json).unwrap();
    std::fs::write(&path, &tampered).unwrap();
    assert!(store.receipts(&db, "project").is_err());
    assert_eq!(std::fs::read(path).unwrap(), tampered);
}

#[test]
fn stale_association_revision_project_mutation_and_idempotent_plan_confirmation() {
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    assert!(
        store
            .prepare_association(&db, "project", anchor, &remote, None)
            .is_err()
    );
    let plan = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let digest = plan.digest().to_owned();
    let receipt = store.confirm_plan(&db, plan, &remote, &digest).unwrap();
    let repeated = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let digest = repeated.digest().to_owned();
    assert_eq!(
        store
            .confirm_plan(&db, repeated, &remote, &digest)
            .unwrap()
            .sequence(),
        receipt.sequence()
    );
    let stale = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let stale_digest = stale.digest().to_owned();
    let current = db.load("project").unwrap();
    db.save(&current, Some(current.revision())).unwrap();
    assert!(
        store
            .confirm_plan(&db, stale, &remote, &stale_digest)
            .is_err()
    );
    let stale = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let stale_digest = stale.digest().to_owned();
    let replacement = store
        .prepare_association(&db, "project", anchor, &remote, Some(assoc.revision()))
        .unwrap();
    let digest = replacement.digest().to_owned();
    let updated = store
        .confirm_association(&db, replacement, &remote, &digest)
        .unwrap();
    assert!(updated.revision() > assoc.revision());
    assert!(
        store
            .confirm_plan(&db, stale, &remote, &stale_digest)
            .is_err()
    );
    assert_eq!(store.receipts(&db, "project").unwrap().len(), 1);
}
#[test]
fn manual_anchor_credential_like_remote_and_wrong_approval_fail_closed() {
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let lib = MemoryLibrary::new(dir.path());
    let local = lib.import(b"manual note").unwrap().0;
    lib.set_project_link(local, "project", false, true).unwrap();
    assert!(
        store
            .prepare_association(&db, "project", local, &remote("owner"), None)
            .is_err()
    );
    assert!(
        store
            .prepare_association(&db, "project", anchor, &remote("ghp_example"), None)
            .is_err()
    );
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    assert!(
        store
            .confirm_association(&db, review, &remote, "wrong")
            .is_err()
    );
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    // Same relative label with distinct reviewed bytes is ambiguous.
    let review = lib
        .prepare_provider_import(
            "com.example.docs",
            "opaque-root",
            "another-doc",
            "Notes.md",
            b"another copy",
        )
        .unwrap();
    let duplicate = lib.commit_provider_import(review).unwrap().0;
    lib.set_project_link(duplicate, "project", false, true)
        .unwrap();
    assert!(
        store
            .prepare_plan(
                &db,
                "project",
                assoc.revision(),
                &remote,
                &[selected, duplicate]
            )
            .is_err()
    );
    let plan = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    assert!(store.confirm_plan(&db, plan, &remote, "wrong").is_err());
    assert!(store.receipts(&db, "project").unwrap().is_empty());
}
#[test]
fn removed_anchor_and_key_loss_cannot_silently_reauthorize() {
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    MemoryLibrary::new(dir.path()).remove(anchor).unwrap();
    assert!(
        store
            .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
            .is_err()
    );
    std::fs::remove_file(dir.path().join(".memory-sync-key")).unwrap();
    assert!(store.association(&db, "project").is_err());
    assert!(store.receipts(&db, "project").is_err());
    assert!(!dir.path().join(".memory-sync-key").exists());
}
