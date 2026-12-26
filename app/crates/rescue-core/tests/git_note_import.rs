use rescue_core::{
    git_fetch::{DecodedPack, decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_note_review::{ApprovedGitNote, GitNoteReview, GitNoteSelection},
    git_remote::parse_advertisement,
    memory_library::{LibraryNote, MemoryLibrary},
};
use std::fs;

const BODY: &[u8] = b"fixture note\n";
const PATH: &str = "Note.md";
const BLOB: &str = "796e90dba6761fd6e44aed9b91fa535a6fb42872";
fn fixture() -> DecodedPack {
    let refs =
        parse_advertisement(include_bytes!("fixtures/upload-pack/advertisement.bin")).unwrap();
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(
        &request,
        include_bytes!("fixtures/upload-pack/response.bin"),
    )
    .unwrap();
    decode_fetch_pack(&request, &envelope).unwrap()
}
fn approved(pack: &DecodedPack, owner: &str, repo: &str, branch: &str) -> ApprovedGitNote {
    let selected = GitNoteSelection {
        owner,
        repo,
        branch,
        commit_id: pack.wanted_commit(),
        path: PATH,
        blob_id: BLOB,
    };
    let review = GitNoteReview::prepare(pack, selected).unwrap();
    let digest = review.digest().to_owned();
    review.confirm(pack, selected, &digest).unwrap()
}

#[test]
fn reviewed_git_copy_persists_exact_source_and_body_distinct_from_manual_and_provider() {
    let root = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(root.path());
    let pack = fixture();
    let manual = library.import_at_path(BODY, Some(PATH)).unwrap().0;
    let provider = library
        .prepare_provider_import("com.example.docs", "root opaque", "doc opaque", PATH, BODY)
        .unwrap();
    let provider = library.commit_provider_import(provider).unwrap().0;
    let review = approved(&pack, "fixture-owner", "fixture-repo", "main");
    assert_eq!(library.list().unwrap().len(), 2);
    let (id, created) = library.import_approved_git_note(review).unwrap();
    assert!(created);
    assert_ne!(id, manual);
    assert_ne!(id, provider);
    let reopened = MemoryLibrary::new(root.path());
    let note = reopened.get(id).unwrap();
    assert_eq!(note.body.as_bytes(), BODY);
    assert_eq!(note.source_path.as_deref(), Some(PATH));
    assert!(note.project_ids.is_empty());
    assert!(!note.provider_verified());
    let source = note.git_source().unwrap();
    assert_eq!(source.owner(), "fixture-owner");
    assert_eq!(source.repo(), "fixture-repo");
    assert_eq!(source.branch(), "main");
    assert_eq!(source.commit_id(), pack.wanted_commit());
    assert_eq!(source.blob_id(), BLOB);
    assert_eq!(source.path(), PATH);
    assert!(reopened.get(manual).unwrap().git_source().is_none());
    assert!(reopened.get(provider).unwrap().git_source().is_none());
    let summary = reopened
        .list()
        .unwrap()
        .into_iter()
        .find(|n| n.id == id)
        .unwrap();
    assert_eq!(summary.git_source().unwrap().blob_id(), BLOB);
    let (same, created) = reopened
        .import_approved_git_note(approved(&pack, "fixture-owner", "fixture-repo", "main"))
        .unwrap();
    assert_eq!(same, id);
    assert!(!created);
    assert_eq!(
        reopened.import_at_path(BODY, Some(PATH)).unwrap(),
        (manual, false)
    );
    reopened
        .set_project_link(id, "project", false, true)
        .unwrap();
    assert!(reopened.get(id).unwrap().git_source().is_some());
    let stored = fs::read_to_string(root.path().join(".memory-library.json")).unwrap();
    assert!(!stored.contains("root opaque"));
    assert!(!stored.contains("doc opaque"));
}

#[test]
fn identical_blob_source_labels_remain_distinct_and_dedupe_exact_identity_only() {
    let root = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(root.path());
    let pack = fixture();
    let mut ids = vec![];
    for (owner, repo, branch) in [
        ("one", "repo", "main"),
        ("two", "repo", "main"),
        ("one", "other", "main"),
        ("one", "repo", "branch"),
    ] {
        ids.push(
            library
                .import_approved_git_note(approved(&pack, owner, repo, branch))
                .unwrap()
                .0,
        );
    }
    assert_eq!(library.list().unwrap().len(), 4);
    assert!(ids.windows(2).all(|pair| pair[0] != pair[1]));
    assert_eq!(
        library
            .import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .unwrap(),
        (ids[0], false)
    );
}

#[test]
fn legacy_copy_remains_readable_and_raw_deserialization_cannot_claim_git_verification() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join(".memory-library.json"),
        br##"{"version":1,"next_id":2,"notes":[{"id":1,"body":"# Old","source_path":"Old.md"}]}"##,
    )
    .unwrap();
    let lib = MemoryLibrary::new(root.path());
    let old = lib.get(1).unwrap();
    assert!(old.git_source().is_none());
    let pack = fixture();
    let id = lib
        .import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap()
        .0;
    assert_eq!(lib.get(1).unwrap().body, "# Old");
    let verified = lib.get(id).unwrap();
    let raw: LibraryNote =
        serde_json::from_value(serde_json::to_value(&verified).unwrap()).unwrap();
    assert!(raw.git_source().is_none());
    let mut modified = verified;
    modified.body = "tampered".into();
    assert!(modified.git_source().is_none());
}

#[test]
fn changed_bound_body_path_note_id_or_source_fails_closed_without_overwrite() {
    for key in [
        "body",
        "source_path",
        "id",
        "owner",
        "repo",
        "branch",
        "commit_id",
        "root_tree_id",
        "blob_id",
        "path",
        "binding",
    ] {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let pack = fixture();
        lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .unwrap();
        let file = root.path().join(".memory-library.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let note = &mut json["notes"][0];
        match key {
            "body" => note["body"] = "tampered".into(),
            "source_path" => note["source_path"] = "Other.md".into(),
            "id" => {
                note["id"] = 2.into();
                json["next_id"] = 3.into();
            }
            "binding" => note["git_evidence"]["binding"] = "f".repeat(64).into(),
            name => note["git_evidence"]["source"][name] = "changed".into(),
        }
        let data = serde_json::to_vec(&json).unwrap();
        fs::write(&file, &data).unwrap();
        assert!(lib.list().is_err(), "{key}");
        assert!(
            lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
                .is_err(),
            "{key}"
        );
        assert_eq!(fs::read(&file).unwrap(), data);
    }
}

#[test]
fn key_loss_and_copy_to_another_private_root_cannot_reverify_evidence() {
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let pack = fixture();
    lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap();
    let other = tempfile::tempdir().unwrap();
    fs::copy(
        root.path().join(".memory-library.json"),
        other.path().join(".memory-library.json"),
    )
    .unwrap();
    assert!(MemoryLibrary::new(other.path()).list().is_err());
    fs::remove_file(root.path().join(".memory-git-key")).unwrap();
    assert!(lib.list().is_err());
    assert!(
        lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .is_err()
    );
}

#[test]
fn deleting_whole_git_evidence_can_only_downgrade_copy_to_manual_not_forge_verification() {
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let pack = fixture();
    let provider = lib
        .prepare_provider_import("com.example.docs", "opaque-root", "opaque-doc", PATH, BODY)
        .unwrap();
    let provider_id = lib.commit_provider_import(provider).unwrap().0;
    let git_id = lib
        .import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap()
        .0;
    let path = root.path().join(".memory-library.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    json["notes"][1]
        .as_object_mut()
        .unwrap()
        .remove("git_evidence");
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    fs::remove_file(root.path().join(".memory-git-key")).unwrap();
    let downgraded = lib.get(git_id).unwrap();
    assert!(!downgraded.provider_verified());
    assert!(downgraded.git_source().is_none());
    assert!(lib.get(provider_id).unwrap().provider_verified());
    let reimported = lib
        .import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap()
        .0;
    assert_ne!(reimported, git_id);
    assert!(lib.get(reimported).unwrap().git_source().is_some());
}

#[cfg(unix)]
#[test]
fn unsafe_git_key_modes_symlink_and_hardlink_fail_closed() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let pack = fixture();
    lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap();
    let key = root.path().join(".memory-git-key");
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(lib.list().is_err());
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    let other = root.path().join("key-copy");
    fs::hard_link(&key, &other).unwrap();
    assert!(lib.list().is_err());
    fs::remove_file(&key).unwrap();
    symlink(&other, &key).unwrap();
    assert!(lib.list().is_err());
    assert!(
        lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .is_err()
    );
}

#[test]
fn new_local_origin_is_mac_bound_and_forged_remote_origin_is_rejected() {
    use rescue_core::git_note_review::GitNoteOrigin;
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let pack = fixture();
    let id = lib
        .import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap()
        .0;
    assert_eq!(
        lib.get(id).unwrap().git_source().unwrap().origin(),
        GitNoteOrigin::LocalSnapshot
    );
    let path = root.path().join(".memory-library.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["notes"][0]["git_evidence"]["version"], 2);
    json["notes"][0]["git_evidence"]["source"]["origin"] = "public_git_hub_shallow_fetch".into();
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(lib.list().is_err());
    assert!(
        lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .is_err()
    );
}

#[test]
fn real_legacy_v1_mac_reopens_as_local_only_and_cannot_be_relabelled_remote() {
    use rescue_core::git_note_review::GitNoteOrigin;
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let pack = fixture();
    let id = lib
        .import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap()
        .0;
    let key: [u8; 32] = fs::read(root.path().join(".memory-git-key"))
        .unwrap()
        .try_into()
        .unwrap();
    let file = root.path().join(".memory-library.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let evidence = &mut json["notes"][0]["git_evidence"];
    evidence.as_object_mut().unwrap().remove("version");
    let source = &mut evidence["source"];
    source.as_object_mut().unwrap().remove("origin");
    let mut hash = blake3::Hasher::new_keyed(&key);
    hash.update(b"agent-rescue/git-object-snapshot-copy/v1\0");
    for field in [
        id.to_le_bytes().as_slice(),
        b"one",
        b"repo",
        b"main",
        pack.wanted_commit().as_bytes(),
        source["root_tree_id"].as_str().unwrap().as_bytes(),
        PATH.as_bytes(),
        BLOB.as_bytes(),
        BODY,
    ] {
        hash.update(&(field.len() as u64).to_le_bytes());
        hash.update(field);
    }
    evidence["binding"] = hash.finalize().to_hex().to_string().into();
    fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    assert_eq!(
        lib.get(id).unwrap().git_source().unwrap().origin(),
        GitNoteOrigin::LocalSnapshot
    );
    assert_eq!(
        lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .unwrap(),
        (id, false)
    );
    json["notes"][0]["git_evidence"]["source"]["origin"] = "public_git_hub_shallow_fetch".into();
    fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(lib.list().is_err());
}

#[test]
fn evidence_downgrade_with_same_exact_body_invalidates_export_and_reconciliation_reviews() {
    use rescue_core::{
        memory_note_export::review_private_note_export,
        memory_reconciliation::{PrivateObservation, PrivateReconciliationReview},
    };
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let pack = fixture();
    let base = lib.import_at_path(b"prior body", Some(PATH)).unwrap().0;
    let git = lib
        .import_approved_git_note(approved(&pack, "one", "repo", "main"))
        .unwrap()
        .0;
    let other = lib.import_at_path(BODY, Some(PATH)).unwrap().0;
    for id in [base, git, other] {
        lib.set_project_link(id, "proj", false, true).unwrap();
    }
    let export = review_private_note_export(&lib, git).unwrap();
    let digest = export.digest().to_owned();
    let reconciliation = PrivateReconciliationReview::prepare(
        &lib,
        "proj",
        "user_label",
        PATH,
        [
            PrivateObservation::Copy(base),
            PrivateObservation::Copy(git),
            PrivateObservation::Copy(other),
        ],
    )
    .unwrap();
    reconciliation.verify_current(&lib).unwrap();
    let path = root.path().join(".memory-library.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let note = json["notes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|note| note["id"].as_u64() == Some(git))
        .unwrap();
    note.as_object_mut().unwrap().remove("git_evidence");
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let changed = lib.get(git).unwrap();
    assert_eq!(changed.body.as_bytes(), BODY);
    assert_eq!(changed.source_path.as_deref(), Some(PATH));
    assert!(changed.git_source().is_none());
    assert!(export.confirm(&lib, git, &digest).is_err());
    assert!(reconciliation.verify_current(&lib).is_err());
}

#[test]
fn malformed_or_downgraded_v2_mac_version_never_reverifies() {
    for version in [0, 1, 3] {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let pack = fixture();
        lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
            .unwrap();
        let path = root.path().join(".memory-library.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        json["notes"][0]["git_evidence"]["version"] = version.into();
        let modified = serde_json::to_vec(&json).unwrap();
        fs::write(&path, &modified).unwrap();
        assert!(lib.list().is_err(), "{version}");
        assert!(
            lib.import_approved_git_note(approved(&pack, "one", "repo", "main"))
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), modified);
    }
}
