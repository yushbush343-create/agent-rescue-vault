use rescue_core::memory_library::MemoryLibrary;
use std::fs;
use tempfile::tempdir;

const AUTHORITY: &str = "com.example.documents";
const ROOT: &str = "private:root/id";
const DOCUMENT: &str = "opaque:document/id";
const PATH: &str = "Plans/Note.md";
const BODY: &[u8] = b"# Note\nReviewed copy\n";

#[test]
fn provider_read_is_reviewed_bound_persisted_and_distinct_from_manual() {
    let root = tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let (manual, _) = lib.import_at_path(BODY, Some(PATH)).unwrap();
    let review = lib
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    assert_eq!(review.path(), PATH);
    assert_eq!(review.markdown().as_bytes(), BODY);
    assert_eq!(lib.list().unwrap().len(), 1);
    let (verified, created) = lib.commit_provider_import(review).unwrap();
    assert!(created);
    assert_ne!(manual, verified);
    lib.set_project_link(verified, "project-a", false, true)
        .unwrap();
    let reopened = MemoryLibrary::new(root.path());
    assert!(!reopened.get(manual).unwrap().provider_verified());
    assert!(reopened.get(verified).unwrap().provider_verified());
    assert_eq!(
        reopened.get(verified).unwrap().project_ids,
        vec!["project-a"]
    );
    assert!(
        reopened
            .list()
            .unwrap()
            .iter()
            .find(|n| n.id == verified)
            .unwrap()
            .provider_verified
    );
    let duplicate = reopened
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    assert_eq!(
        reopened.commit_provider_import(duplicate).unwrap(),
        (verified, false)
    );
    assert_eq!(
        reopened.import_at_path(BODY, Some(PATH)).unwrap(),
        (manual, false)
    );
    let stored = fs::read_to_string(root.path().join(".memory-library.json")).unwrap();
    for raw in [AUTHORITY, ROOT, DOCUMENT] {
        assert!(!stored.contains(raw));
    }
}

#[test]
fn same_provider_document_identity_is_stable_but_content_and_path_are_distinct_copies() {
    let root = tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let import = |root_id: &str, document_id: &str, path: &str, bytes: &[u8]| {
        let review = lib
            .prepare_provider_import(AUTHORITY, root_id, document_id, path, bytes)
            .unwrap();
        lib.get(lib.commit_provider_import(review).unwrap().0)
            .unwrap()
    };
    let a = import(ROOT, DOCUMENT, PATH, BODY);
    let b = import(ROOT, DOCUMENT, PATH, b"# Updated");
    let renamed = import(ROOT, DOCUMENT, "Renamed.md", BODY);
    let other_doc = import(ROOT, "other:doc", PATH, BODY);
    let other_root = import("other:root", DOCUMENT, PATH, BODY);
    assert_ne!(a.id, b.id);
    assert_ne!(a.id, renamed.id);
    assert!(a.same_provider_document(&b));
    assert!(a.same_provider_document(&renamed));
    assert!(a.same_provider_vault(&other_doc));
    assert!(!a.same_provider_document(&other_doc));
    assert!(!a.same_provider_vault(&other_root));
    assert!(!a.same_provider_document(&other_root));
}

#[test]
fn review_cannot_be_committed_to_a_different_private_library() {
    let root = tempdir().unwrap();
    let other_root = tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let other = MemoryLibrary::new(other_root.path());
    let review = lib
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    // Initialize other library's distinct secret.
    let _ = other
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    assert!(other.commit_provider_import(review).is_err());
    assert!(other.list().unwrap().is_empty());
    assert!(lib.list().unwrap().is_empty());
    let first = lib
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    let second = other
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    let first = lib
        .get(lib.commit_provider_import(first).unwrap().0)
        .unwrap();
    let second = other
        .get(other.commit_provider_import(second).unwrap().0)
        .unwrap();
    assert!(!first.same_provider_vault(&second));
    assert!(!first.same_provider_document(&second));
}

#[test]
fn tampered_provider_evidence_or_bound_data_is_rejected() {
    for mutation in [
        "body",
        "source_path",
        "id",
        "root_fingerprint",
        "document_fingerprint",
        "binding",
    ] {
        let root = tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let review = lib
            .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
            .unwrap();
        lib.commit_provider_import(review).unwrap();
        let file = root.path().join(".memory-library.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let note = &mut json["notes"][0];
        match mutation {
            "body" => note["body"] = "# Tampered".into(),
            "source_path" => note["source_path"] = "Tampered.md".into(),
            "id" => {
                note["id"] = 2.into();
                json["next_id"] = 3.into();
            }
            m => note["provider_evidence"][m] = "f".repeat(64).into(),
        }
        fs::write(file, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(lib.list().is_err(), "tampered {mutation}");
    }
}

#[test]
fn legacy_manual_note_reopens_without_key_or_provenance() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join(".memory-library.json"),
        br##"{"version":1,"next_id":2,"notes":[{"id":1,"body":"# Old","source_path":"Old.md"}]}"##,
    )
    .unwrap();
    let lib = MemoryLibrary::new(root.path());
    assert!(!lib.get(1).unwrap().provider_verified());
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, "../unsafe.md", BODY)
            .is_err()
    );
    assert!(
        lib.prepare_provider_import("bad@auth", ROOT, DOCUMENT, PATH, BODY)
            .is_err()
    );
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, ROOT, PATH, BODY)
            .is_err()
    );
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, &[0xff])
            .is_err()
    );
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, &vec![b'x'; 65537])
            .is_err()
    );
    assert!(!root.path().join(".memory-provider-key").exists());
    assert_eq!(lib.list().unwrap().len(), 1);
}

#[test]
fn missing_or_corrupt_private_key_never_regenerates_for_verified_snapshot() {
    let root = tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let review = lib
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    lib.commit_provider_import(review).unwrap();
    let key = root.path().join(".memory-provider-key");
    fs::remove_file(&key).unwrap();
    assert!(lib.list().is_err());
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
            .is_err()
    );
    assert!(!key.exists());
    fs::write(&key, b"wrong key").unwrap();
    assert!(lib.list().is_err());
}

#[test]
fn only_library_validated_unmodified_objects_report_provider_evidence() {
    let root = tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let review = lib
        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
        .unwrap();
    let (id, _) = lib.commit_provider_import(review).unwrap();
    let mut note = lib.get(id).unwrap();
    assert!(note.provider_verified());
    let raw = serde_json::to_vec(&note).unwrap();
    let mut untrusted: rescue_core::memory_library::LibraryNote =
        serde_json::from_slice(&raw).unwrap();
    assert!(!untrusted.provider_verified());
    untrusted.body.push_str("changed");
    assert!(!untrusted.provider_verified());
    note.body.push_str("changed");
    assert!(!note.provider_verified());
}

#[cfg(unix)]
#[test]
fn private_key_rejects_symlink_hardlink_and_excess_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempdir().unwrap();
    let external = tempdir().unwrap();
    let target = external.path().join("key");
    fs::write(&target, [7_u8; 32]).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    let key = root.path().join(".memory-provider-key");
    let lib = MemoryLibrary::new(root.path());
    symlink(&target, &key).unwrap();
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
            .is_err()
    );
    fs::remove_file(&key).unwrap();
    fs::hard_link(&target, &key).unwrap();
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
            .is_err()
    );
    fs::remove_file(&key).unwrap();
    fs::write(&key, [5_u8; 32]).unwrap();
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        lib.prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
            .is_err()
    );
    assert_eq!(fs::read(&target).unwrap(), vec![7_u8; 32]);
    assert!(lib.list().unwrap().is_empty());
}

#[test]
fn concurrent_review_preparation_and_commit_deduplicate_with_one_private_key() {
    let root = tempdir().unwrap();
    let library = MemoryLibrary::new(root.path());
    let (results, notes) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let review = library
                        .prepare_provider_import(AUTHORITY, ROOT, DOCUMENT, PATH, BODY)
                        .unwrap();
                    library.commit_provider_import(review).unwrap()
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        (results, library.list().unwrap())
    });
    assert_eq!(notes.len(), 1);
    assert!(notes[0].provider_verified);
    assert!(results.iter().all(|(id, _)| *id == notes[0].id));
    assert_eq!(results.iter().filter(|(_, created)| *created).count(), 1);
}
