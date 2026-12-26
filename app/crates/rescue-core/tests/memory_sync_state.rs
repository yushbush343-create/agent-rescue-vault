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

#[test]
fn reviewed_comparisons_are_exact_copy_and_snapshot_observations_not_actions() {
    use rescue_core::memory_sync_state::{SyncNoteChangeKind as K, SyncPlanSelection};
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let lib = MemoryLibrary::new(dir.path());
    let remote = remote("owner");
    let association = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = association.digest().to_owned();
    let association = store
        .confirm_association(&db, association, &remote, &digest)
        .unwrap();
    let selections = [
        SyncPlanSelection::LocalCopy(selected),
        SyncPlanSelection::RemotePath("Note.md".into()),
        SyncPlanSelection::RemotePath("Missing.md".into()),
    ];
    let plan = store
        .prepare_comparison_plan(&db, "project", association.revision(), &remote, &selections)
        .unwrap();
    assert_eq!(
        plan.comparisons()
            .iter()
            .map(|r| r.kind())
            .collect::<Vec<_>>(),
        [
            K::MissingFromObservations,
            K::RemoteSnapshotOnly,
            K::LocalCopyOnly
        ]
    );
    assert_eq!(
        plan.comparisons()[1].remote_blob_id(),
        Some("796e90dba6761fd6e44aed9b91fa535a6fb42872")
    );
    assert_eq!(plan.comparisons()[2].local_note_id(), Some(selected));
    assert!(!plan.as_str().contains("private contents"));
    let digest = plan.digest().to_owned();
    let receipt = store.confirm_plan(&db, plan, &remote, &digest).unwrap();
    let counts = receipt.comparison_counts().unwrap();
    assert_eq!(counts.remote_snapshot_only, 1);
    assert_eq!(counts.local_copy_only, 1);
    assert_eq!(counts.missing_from_observations, 1);
    let note = lib
        .prepare_provider_import(
            "com.example.docs",
            "opaque-root",
            "note-doc",
            "Note.md",
            b"fixture note\n",
        )
        .unwrap();
    let same = lib.commit_provider_import(note).unwrap().0;
    lib.set_project_link(same, "project", false, true).unwrap();
    let note = lib
        .prepare_provider_import(
            "com.example.docs",
            "opaque-root",
            "note-doc",
            "Note.md",
            b"different",
        )
        .unwrap();
    let changed = lib.commit_provider_import(note).unwrap().0;
    lib.set_project_link(changed, "project", false, true)
        .unwrap();
    for (id, expected) in [(same, K::Identical), (changed, K::Different)] {
        let plan = store
            .prepare_plan(&db, "project", association.revision(), &remote, &[id])
            .unwrap();
        let row = &plan.comparisons()[0];
        assert_eq!(row.kind(), expected);
        assert_eq!(row.local_note_id(), Some(id));
        assert_eq!(
            row.remote_blob_id(),
            Some("796e90dba6761fd6e44aed9b91fa535a6fb42872")
        );
    }
    let plan = store
        .prepare_comparison_plan(
            &db,
            "project",
            association.revision(),
            &remote,
            &[SyncPlanSelection::RemotePath("Note.md".into())],
        )
        .unwrap();
    assert_eq!(plan.comparisons()[0].kind(), K::UnknownLocalUnselected);
}

#[test]
fn remote_only_plan_is_stale_if_matching_local_copy_appears_or_is_relinked() {
    use rescue_core::memory_sync_state::SyncPlanSelection;
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let lib = MemoryLibrary::new(dir.path());
    let remote = remote("owner");
    let association = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = association.digest().to_owned();
    let association = store
        .confirm_association(&db, association, &remote, &digest)
        .unwrap();
    let select = [SyncPlanSelection::RemotePath("Note.md".into())];
    let before = store
        .prepare_comparison_plan(&db, "project", association.revision(), &remote, &select)
        .unwrap();
    let digest = before.digest().to_owned();
    let note = lib
        .prepare_provider_import(
            "com.example.docs",
            "opaque-root",
            "note-doc",
            "Note.md",
            b"matching local path",
        )
        .unwrap();
    let id = lib.commit_provider_import(note).unwrap().0;
    lib.set_project_link(id, "project", false, true).unwrap();
    assert!(store.confirm_plan(&db, before, &remote, &digest).is_err());
    let before = store
        .prepare_comparison_plan(&db, "project", association.revision(), &remote, &select)
        .unwrap();
    let digest = before.digest().to_owned();
    lib.set_project_link(id, "project", true, false).unwrap();
    assert!(store.confirm_plan(&db, before, &remote, &digest).is_err());
    let plan = store
        .prepare_comparison_plan(&db, "project", association.revision(), &remote, &select)
        .unwrap();
    let digest = plan.digest().to_owned();
    let receipt = store.confirm_plan(&db, plan, &remote, &digest).unwrap();
    assert!(receipt.note_ids().is_empty());
    assert_eq!(receipt.comparison_counts().unwrap().remote_snapshot_only, 1);
}

#[test]
fn ineligible_remote_path_is_unknown_not_local_only_or_missing() {
    use rescue_core::memory_sync_state::{SyncNoteChangeKind as K, SyncPlanSelection};
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(repo.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(result.status.success(), "{args:?}");
        result.stdout
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    git(&["config", "user.name", "Fixture"]);
    git(&["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(repo.path().join("Notes.md"), [0xff]).unwrap();
    std::fs::create_dir(repo.path().join("Directory.md")).unwrap();
    std::fs::write(repo.path().join("Directory.md/Child.md"), "# Notes").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "fixture"]);
    let wanted = String::from_utf8(git(&["rev-parse", "HEAD"]))
        .unwrap()
        .trim()
        .to_owned();
    let mut child = Command::new("git")
        .current_dir(repo.path())
        .args(["pack-objects", "--stdout", "--revs", "--window=0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(&mut child.stdin.as_mut().unwrap(), "{wanted}").unwrap();
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let mut response = b"0008NAK\n".to_vec();
    response.extend(output.stdout);
    let refs = rescue_core::git_remote::RemoteRefs {
        head: None,
        default_branch: None,
        branches: [("main".into(), wanted.clone())].into(),
    };
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, &response).unwrap(),
    )
    .unwrap();
    let remote =
        VerifiedPublicGitSnapshot::from_local_snapshot(pack, "owner", "repo", "main", &wanted)
            .unwrap();
    let (dir, anchor, selected, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let plan = store
        .prepare_comparison_plan(
            &db,
            "project",
            assoc.revision(),
            &remote,
            &[
                SyncPlanSelection::LocalCopy(selected),
                SyncPlanSelection::RemotePath("Directory.md".into()),
            ],
        )
        .unwrap();
    assert!(
        plan.comparisons()
            .iter()
            .all(|r| r.kind() == K::UnknownRemoteIneligible && r.remote_blob_id().is_none())
    );
    let digest = plan.digest().to_owned();
    let receipt = store.confirm_plan(&db, plan, &remote, &digest).unwrap();
    assert_eq!(
        receipt
            .comparison_counts()
            .unwrap()
            .unknown_remote_ineligible,
        2
    );
}

#[cfg(unix)]
#[test]
fn legacy_scope_receipt_without_comparison_counts_keeps_original_mac_compatibility() {
    use std::os::unix::fs::MetadataExt;
    fn mac(key: &[u8; 32], domain: &[u8], fields: &[&[u8]]) -> String {
        let mut hash = blake3::Hasher::new_keyed(key);
        hash.update(domain);
        for field in fields {
            hash.update(&(field.len() as u64).to_le_bytes());
            hash.update(field);
        }
        hash.finalize().to_hex().to_string()
    }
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
    let plan = store
        .prepare_plan(&db, "project", assoc.revision(), &remote, &[selected])
        .unwrap();
    let digest = plan.digest().to_owned();
    store.confirm_plan(&db, plan, &remote, &digest).unwrap();
    let file = dir.path().join(".memory-sync-state.json");
    let raw = std::fs::read_to_string(&file).unwrap();
    let mut snapshot = raw
        .split_once(",\"snapshot\":")
        .unwrap()
        .1
        .strip_suffix('}')
        .unwrap()
        .to_owned();
    let idx = snapshot.find(",\"comparison_counts\":{").unwrap();
    let end = idx + snapshot[idx..].find('}').unwrap() + 1;
    snapshot.replace_range(idx..end, "");
    let key: [u8; 32] = std::fs::read(dir.path().join(".memory-sync-key"))
        .unwrap()
        .try_into()
        .unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let meta = std::fs::metadata(&root).unwrap();
    let scope = mac(
        &key,
        b"agent-rescue/sync-library-scope/v1\0",
        &[
            root.as_os_str().as_encoded_bytes(),
            &meta.dev().to_le_bytes(),
            &meta.ino().to_le_bytes(),
        ],
    );
    let tag = mac(
        &key,
        b"agent-rescue/sync-state-store/v1\0",
        &[scope.as_bytes(), snapshot.as_bytes()],
    );
    std::fs::write(
        &file,
        format!("{{\"mac\":\"{tag}\",\"snapshot\":{snapshot}}}"),
    )
    .unwrap();
    let old = store.receipts(&db, "project").unwrap();
    assert_eq!(old.len(), 1);
    assert!(old[0].comparison_counts().is_none());
    assert_eq!(old[0].note_ids(), &[selected]);
}

fn replacement_copy(dir: &std::path::Path, body: &[u8]) -> u64 {
    let lib = MemoryLibrary::new(dir);
    let review = lib
        .prepare_provider_import(
            "com.example.docs",
            "opaque-root",
            "replacement-doc",
            "Note.md",
            body,
        )
        .unwrap();
    let id = lib.commit_provider_import(review).unwrap().0;
    lib.set_project_link(id, "project", false, true).unwrap();
    id
}
fn commit_review() -> rescue_core::git_write_plan::GitCommitReview<'static> {
    rescue_core::git_write_plan::GitCommitReview {
        author_name: "Fixture",
        author_email: "fixture@example.invalid",
        unix_seconds: 1234,
        timezone: "+0000",
        message: "Review note replacement",
    }
}
#[test]
fn replacement_draft_is_exact_selected_copy_and_historical_existing_git_path_only() {
    use rescue_core::git_write_plan::GitWriteObjectKind;
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let body = b"# private replacement\nwith exact bytes\r\n";
    let selected = replacement_copy(dir.path(), body);
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let state_path = dir.path().join(".memory-sync-state.json");
    let state_before = std::fs::read(&state_path).unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    assert_eq!(draft.write_plan().path(), "Note.md");
    assert_eq!(draft.write_plan().replacement_body().as_bytes(), body);
    assert!(draft.display_body().contains("\\u{d}"));
    assert_eq!(
        draft.write_plan().intent().old_oid(),
        remote.source().commit_id()
    );
    assert_eq!(
        draft.write_plan().old_blob_id(),
        "796e90dba6761fd6e44aed9b91fa535a6fb42872"
    );
    assert_ne!(
        draft.write_plan().old_blob_id(),
        draft.write_plan().new_blob_id()
    );
    assert!(!draft.as_str().contains("private replacement"));
    let digest = draft.digest().to_owned();
    let intent = store
        .confirm_replacement_draft(&db, draft, &remote, &digest)
        .unwrap();
    assert!(!intent.intent().force() && !intent.intent().create() && !intent.intent().delete());
    let replacement = intent
        .objects()
        .iter()
        .find(|o| o.kind() == GitWriteObjectKind::Blob)
        .unwrap();
    assert_eq!(replacement.as_bytes(), body);
    assert_eq!(std::fs::read(state_path).unwrap(), state_before);
    assert!(store.receipts(&db, "project").unwrap().is_empty());
}
#[test]
fn unchanged_local_only_and_wrong_vault_selected_copy_cannot_make_replacement_draft() {
    let (dir, anchor, local_only, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let unchanged = replacement_copy(dir.path(), b"fixture note\n");
    let lib = MemoryLibrary::new(dir.path());
    let review = lib
        .prepare_provider_import(
            "com.example.docs",
            "other-root",
            "same-path-doc",
            "Note.md",
            b"unrelated vault body",
        )
        .unwrap();
    let wrong = lib.commit_provider_import(review).unwrap().0;
    lib.set_project_link(wrong, "project", false, true).unwrap();
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    for id in [unchanged, local_only, wrong] {
        assert!(
            store
                .prepare_replacement_draft(
                    &db,
                    "project",
                    assoc.revision(),
                    &remote,
                    id,
                    &commit_review()
                )
                .is_err()
        );
    }
}
#[test]
fn replacement_draft_confirmation_rejects_modified_scope_stale_copy_and_cross_database() {
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let selected = replacement_copy(dir.path(), b"new exact private body");
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let make = || {
        store
            .prepare_replacement_draft(
                &db,
                "project",
                assoc.revision(),
                &remote,
                selected,
                &commit_review(),
            )
            .unwrap()
    };
    assert!(
        store
            .confirm_replacement_draft(&db, make(), &remote, "wrong")
            .is_err()
    );
    let draft = make();
    let digest = draft.digest().to_owned();
    assert!(
        store
            .confirm_replacement_draft(&db, draft, &super_remote(), &digest)
            .is_err()
    );
    let other = tempfile::tempdir().unwrap();
    let other_db = DatabaseStore::new(other.path());
    other_db
        .save(&Project::new("project", "Private Project").unwrap(), None)
        .unwrap();
    let draft = make();
    let digest = draft.digest().to_owned();
    assert!(
        store
            .confirm_replacement_draft(&other_db, draft, &remote, &digest)
            .is_err()
    );
    let draft = make();
    let digest = draft.digest().to_owned();
    MemoryLibrary::new(dir.path())
        .set_project_link(selected, "project", true, false)
        .unwrap();
    assert!(
        store
            .confirm_replacement_draft(&db, draft, &remote, &digest)
            .is_err()
    );
    assert!(store.receipts(&db, "project").unwrap().is_empty());
}

#[test]
fn replacement_draft_denies_cross_store_even_with_same_db_and_copy_ids() {
    let (dir, anchor, _, _) = fixture();
    let (other, other_anchor, _, _) = fixture();
    let selected = replacement_copy(dir.path(), b"same copy body");
    let other_selected = replacement_copy(other.path(), b"same copy body");
    assert_eq!(selected, other_selected);
    assert_eq!(anchor, other_anchor);
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let other_store = SyncStateStore::new(other.path());
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let review = other_store
        .prepare_association(&db, "project", other_anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let other_assoc = other_store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    assert_eq!(assoc.revision(), other_assoc.revision());
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    assert!(
        other_store
            .confirm_replacement_draft(&db, draft, &remote, &digest)
            .is_err()
    );
}
#[test]
fn replacement_draft_rejects_new_case_folded_ambiguity_and_reassociation() {
    let (dir, anchor, _, _) = fixture();
    let selected = replacement_copy(dir.path(), b"new note");
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let lib = MemoryLibrary::new(dir.path());
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let make = || {
        store.prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
    };
    let draft = make().unwrap();
    let digest = draft.digest().to_owned();
    let review = lib
        .prepare_provider_import(
            "com.example.docs",
            "opaque-root",
            "case-doc",
            "note.md",
            b"ambiguous case",
        )
        .unwrap();
    let case_id = lib.commit_provider_import(review).unwrap().0;
    lib.set_project_link(case_id, "project", false, true)
        .unwrap();
    assert!(
        store
            .confirm_replacement_draft(&db, draft, &remote, &digest)
            .is_err()
    );
    assert!(make().is_err());
    lib.remove(case_id).unwrap();
    let draft = make().unwrap();
    let digest = draft.digest().to_owned();
    let review = store
        .prepare_association(&db, "project", anchor, &remote, Some(assoc.revision()))
        .unwrap();
    let replacement_digest = review.digest().to_owned();
    store
        .confirm_association(&db, review, &remote, &replacement_digest)
        .unwrap();
    assert!(
        store
            .confirm_replacement_draft(&db, draft, &remote, &digest)
            .is_err()
    );
}

#[test]
fn uncertain_attempt_blocks_branch_across_reopen_until_explicit_local_reconciliation() {
    use rescue_core::memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus};
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let selected = replacement_copy(dir.path(), b"secret fixture private candidate");
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    let attempt = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let record = attempt.record().clone();
    assert_eq!(record.status(), SyncAttemptStatus::Planned);
    let id = record.sequence();
    let rev = record.revision();
    drop(attempt); // No actual transport; simulated uncertainty is explicit.
    let uncertain = store
        .mark_simulated_uncertainty(&db, "project", id, rev)
        .unwrap();
    assert_eq!(uncertain.status(), SyncAttemptStatus::Uncertain);
    assert_eq!(uncertain.evidence(), SyncAttemptEvidence::LocalSimulation);
    assert!(
        store
            .mark_simulated_uncertainty(&db, "project", id, rev)
            .is_err()
    );
    let reopened = SyncStateStore::new(dir.path());
    assert_eq!(
        reopened.attempts(&db, "project").unwrap()[0].status(),
        SyncAttemptStatus::Uncertain
    );
    assert!(
        reopened
            .prepare_replacement_draft(
                &db,
                "project",
                assoc.revision(),
                &remote,
                selected,
                &commit_review()
            )
            .is_err()
    );
    assert!(
        reopened
            .reconcile_local_attempt(&db, "project", id, uncertain.revision(), &super_remote())
            .is_err()
    );
    let resolved = reopened
        .reconcile_local_attempt(&db, "project", id, uncertain.revision(), &remote)
        .unwrap();
    assert_eq!(resolved.status(), SyncAttemptStatus::NotSent);
    assert_eq!(
        resolved.evidence(),
        SyncAttemptEvidence::LocalSnapshotReconciled
    );
    assert_eq!(resolved.observed_tip(), Some(remote.source().commit_id()));
    let draft = reopened
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    assert!(
        reopened
            .confirm_replacement_attempt(&db, draft, &remote, &digest)
            .is_err()
    );
    assert_eq!(reopened.attempts(&db, "project").unwrap().len(), 1);
    let raw = std::fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
    for forbidden in [
        "secret fixture private candidate",
        "Note.md",
        "Fixture",
        "fixture@example.invalid",
        "opaque-root",
    ] {
        assert!(!raw.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn local_rehearsal_report_acceptance_is_not_verified_ref_and_blocks_until_reconciled() {
    use rescue_core::{
        git_receive_rehearsal::prepare_local_receive_pack_rehearsal,
        git_write_plan::GitWriteLease,
        memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus},
    };
    fn pkt(line: &str) -> String {
        format!("{:04x}{line}", line.len() + 4)
    }
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let selected = replacement_copy(dir.path(), b"private replacement");
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    let start = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let (record, intent) = start.into_parts();
    let ad = format!(
        "{}0000",
        pkt(&format!(
            "{} refs/heads/main\0report-status object-format=sha1\n",
            record.old_oid()
        ))
    );
    let rehearsal = prepare_local_receive_pack_rehearsal(
        intent,
        GitWriteLease {
            owner: "owner",
            repo: "repo",
            branch: "main",
            observed_tip: record.old_oid(),
        },
        ad.as_bytes(),
    )
    .unwrap();
    let report = format!("{}{}0000", pkt("unpack ok\n"), pkt("ok refs/heads/main\n"));
    let accepted = store
        .record_local_rehearsal_report(
            &db,
            "project",
            record.sequence(),
            record.revision(),
            &rehearsal,
            report.as_bytes(),
        )
        .unwrap();
    assert_eq!(accepted.status(), SyncAttemptStatus::ReportAccepted);
    assert_eq!(
        accepted.evidence(),
        SyncAttemptEvidence::LocalRehearsalReport
    );
    assert!(accepted.observed_tip().is_none());
    assert!(
        store
            .prepare_replacement_draft(
                &db,
                "project",
                assoc.revision(),
                &remote,
                selected,
                &commit_review()
            )
            .is_err()
    );
    assert!(
        store
            .record_local_rehearsal_report(
                &db,
                "project",
                record.sequence(),
                record.revision(),
                &rehearsal,
                report.as_bytes()
            )
            .is_err()
    );
    let resolved = store
        .reconcile_local_attempt(
            &db,
            "project",
            accepted.sequence(),
            accepted.revision(),
            &remote,
        )
        .unwrap();
    assert_eq!(resolved.status(), SyncAttemptStatus::NotSent);
}

#[test]
fn planned_cancel_and_cross_database_attempt_mutation_fail_closed() {
    use rescue_core::memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus};
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let selected = replacement_copy(dir.path(), b"target private");
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    let start = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let record = start.record().clone();
    drop(start);
    let other = tempfile::tempdir().unwrap();
    let other_db = DatabaseStore::new(other.path());
    other_db
        .save(&Project::new("project", "Private Project").unwrap(), None)
        .unwrap();
    assert!(
        store
            .cancel_planned_attempt(&other_db, "project", record.sequence(), record.revision())
            .is_err()
    );
    let cancelled = store
        .cancel_planned_attempt(&db, "project", record.sequence(), record.revision())
        .unwrap();
    assert_eq!(cancelled.status(), SyncAttemptStatus::NotSent);
    assert_eq!(cancelled.evidence(), SyncAttemptEvidence::LocalPlan);
    assert!(
        store
            .mark_simulated_uncertainty(&db, "project", record.sequence(), cancelled.revision())
            .is_err()
    );
}

#[test]
fn unresolved_attempt_blocks_case_insensitive_repo_across_other_project_associations() {
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let lib = MemoryLibrary::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let selected = replacement_copy(dir.path(), b"new note");
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    let start = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let record = start.record().clone();
    drop(start);
    let uncertain = store
        .mark_simulated_uncertainty(&db, "project", record.sequence(), record.revision())
        .unwrap();
    db.save(
        &Project::new("other-project", "Another Project").unwrap(),
        None,
    )
    .unwrap();
    lib.set_project_link(anchor, "other-project", false, true)
        .unwrap();
    lib.set_project_link(selected, "other-project", false, true)
        .unwrap();
    let upper = remote_case_fixture("OWNER");
    let review = store
        .prepare_association(&db, "other-project", anchor, &upper, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let other = store
        .confirm_association(&db, review, &upper, &digest)
        .unwrap();
    assert!(
        store
            .prepare_replacement_draft(
                &db,
                "other-project",
                other.revision(),
                &upper,
                selected,
                &commit_review()
            )
            .is_err()
    );
    assert!(
        store
            .reconcile_local_attempt(
                &db,
                "project",
                record.sequence(),
                uncertain.revision(),
                &upper
            )
            .is_err()
    );
    store
        .reconcile_local_attempt(
            &db,
            "project",
            record.sequence(),
            uncertain.revision(),
            &remote,
        )
        .unwrap();
    assert!(
        store
            .prepare_replacement_draft(
                &db,
                "other-project",
                other.revision(),
                &upper,
                selected,
                &commit_review()
            )
            .is_ok()
    );
}
fn remote_case_fixture(owner: &str) -> VerifiedPublicGitSnapshot {
    remote(owner)
}

#[test]
fn tampered_verified_ref_status_is_never_returned_as_evidence() {
    let (dir, anchor, _, _) = fixture();
    let db = DatabaseStore::new(dir.path());
    let store = SyncStateStore::new(dir.path());
    let selected = replacement_copy(dir.path(), b"new note");
    let remote = remote("owner");
    let review = store
        .prepare_association(&db, "project", anchor, &remote, None)
        .unwrap();
    let digest = review.digest().to_owned();
    let assoc = store
        .confirm_association(&db, review, &remote, &digest)
        .unwrap();
    let draft = store
        .prepare_replacement_draft(
            &db,
            "project",
            assoc.revision(),
            &remote,
            selected,
            &commit_review(),
        )
        .unwrap();
    let digest = draft.digest().to_owned();
    let start = store
        .confirm_replacement_attempt(&db, draft, &remote, &digest)
        .unwrap();
    let new_oid = start.record().new_oid().to_owned();
    drop(start);
    let path = dir.path().join(".memory-sync-state.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let attempt = &mut json["snapshot"]["attempts"][0];
    attempt["status"] = "verified_ref".into();
    attempt["evidence"] = "authenticated_ref_verified".into();
    attempt["revision"] = 2.into();
    attempt["observed_tip"] = new_oid.into();
    let tampered = serde_json::to_vec(&json).unwrap();
    std::fs::write(&path, &tampered).unwrap();
    assert!(store.attempts(&db, "project").is_err());
    assert!(
        store
            .prepare_replacement_draft(
                &db,
                "project",
                assoc.revision(),
                &remote,
                selected,
                &commit_review()
            )
            .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), tampered);
}

#[test]
fn local_rejection_is_terminal_while_malformed_report_remains_uncertain() {
    use rescue_core::{
        git_receive_rehearsal::prepare_local_receive_pack_rehearsal,
        git_write_plan::GitWriteLease,
        memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus},
    };
    fn pkt(line: &str) -> String {
        format!("{:04x}{line}", line.len() + 4)
    }
    for (report, expected) in [
        (
            format!(
                "{}{}0000",
                pkt("unpack ok\n"),
                pkt("ng refs/heads/main local fixture rejection\n")
            ),
            SyncAttemptStatus::Rejected,
        ),
        ("bad report".to_owned(), SyncAttemptStatus::Uncertain),
    ] {
        let (dir, anchor, _, _) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let selected = replacement_copy(dir.path(), b"private copy");
        let remote = remote("owner");
        let review = store
            .prepare_association(&db, "project", anchor, &remote, None)
            .unwrap();
        let digest = review.digest().to_owned();
        let assoc = store
            .confirm_association(&db, review, &remote, &digest)
            .unwrap();
        let draft = store
            .prepare_replacement_draft(
                &db,
                "project",
                assoc.revision(),
                &remote,
                selected,
                &commit_review(),
            )
            .unwrap();
        let digest = draft.digest().to_owned();
        let (record, intent) = store
            .confirm_replacement_attempt(&db, draft, &remote, &digest)
            .unwrap()
            .into_parts();
        let ad = format!(
            "{}0000",
            pkt(&format!(
                "{} refs/heads/main\0report-status object-format=sha1\n",
                record.old_oid()
            ))
        );
        let rehearsal = prepare_local_receive_pack_rehearsal(
            intent,
            GitWriteLease {
                owner: "owner",
                repo: "repo",
                branch: "main",
                observed_tip: record.old_oid(),
            },
            ad.as_bytes(),
        )
        .unwrap();
        let updated = store
            .record_local_rehearsal_report(
                &db,
                "project",
                record.sequence(),
                record.revision(),
                &rehearsal,
                report.as_bytes(),
            )
            .unwrap();
        assert_eq!(updated.status(), expected);
        assert_eq!(
            updated.evidence(),
            SyncAttemptEvidence::LocalRehearsalReport
        );
        assert_eq!(
            store
                .prepare_replacement_draft(
                    &db,
                    "project",
                    assoc.revision(),
                    &remote,
                    selected,
                    &commit_review()
                )
                .is_err(),
            expected == SyncAttemptStatus::Uncertain
        );
        let persisted =
            std::fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
        assert!(!persisted.contains("local fixture rejection"));
        assert!(!persisted.contains("bad report"));
    }
}
