//! Independent audit of scoped Git transport and metadata-only sync review.
use rescue_core::{
    Project,
    database::DatabaseStore,
    git_fetch::{decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_remote::parse_advertisement,
    memory_library::MemoryLibrary,
    memory_sync_state::SyncStateStore,
};
use std::fs;

fn remote() -> VerifiedPublicGitSnapshot {
    let refs =
        parse_advertisement(include_bytes!("fixtures/upload-pack/advertisement.bin")).unwrap();
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(
        &request,
        include_bytes!("fixtures/upload-pack/response.bin"),
    )
    .unwrap();
    let pack = decode_fetch_pack(&request, &envelope).unwrap();
    VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        "owner-label",
        "repo-label",
        "main",
        request.object_id(),
    )
    .unwrap()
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
fn local_snapshot_label_cannot_become_public_or_authenticated_origin_by_state_edit() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    db.save(&Project::new("p", "Private project name").unwrap(), None)
        .unwrap();
    let library = MemoryLibrary::new(dir.path());
    let anchor = provider_copy(&library, "Anchor.md", b"PRIVATE_ANCHOR_CANARY");
    let selected = provider_copy(&library, "Selected.md", b"PRIVATE_SELECTED_CANARY");
    let store = SyncStateStore::new(dir.path());
    let remote = remote();
    let preview = store
        .prepare_association(&db, "p", anchor, &remote, None)
        .unwrap();
    let digest = preview.digest().to_owned();
    let association = store
        .confirm_association(&db, preview, &remote, &digest)
        .unwrap();
    assert!(!association.remote().is_public_fetch());
    let plan = store
        .prepare_plan(&db, "p", association.revision(), &remote, &[selected])
        .unwrap();
    let digest = plan.digest().to_owned();
    let receipt = store.confirm_plan(&db, plan, &remote, &digest).unwrap();
    assert!(!receipt.is_public_fetch());
    let file = dir.path().join(".memory-sync-state.json");
    let bytes = fs::read(&file).unwrap();
    let stored = std::str::from_utf8(&bytes).unwrap();
    for private in [
        "PRIVATE_ANCHOR_CANARY",
        "PRIVATE_SELECTED_CANARY",
        "opaque-root",
        "fixture.docs",
        "Private project name",
    ] {
        assert!(!stored.contains(private));
    }
    for target in ["association", "receipt"] {
        let mut forged: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if target == "association" {
            forged["snapshot"]["associations"][0]["remote"]["public_fetch"] = true.into();
        } else {
            forged["snapshot"]["receipts"][0]["public_fetch"] = true.into();
        }
        let tampered = serde_json::to_vec(&forged).unwrap();
        fs::write(&file, &tampered).unwrap();
        assert!(store.association(&db, "p").is_err());
        assert!(store.receipts(&db, "p").is_err());
        assert_eq!(fs::read(&file).unwrap(), tampered);
    }
    fs::write(&file, &bytes).unwrap();
    assert!(
        !store
            .association(&db, "p")
            .unwrap()
            .unwrap()
            .remote()
            .is_public_fetch()
    );
    assert!(!store.receipts(&db, "p").unwrap()[0].is_public_fetch());
}

#[cfg(unix)]
#[test]
fn copied_sync_state_and_keys_cannot_authorize_recreated_same_path_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    fs::create_dir(&root).unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    db.save(&Project::new("p", "Project").unwrap(), None)
        .unwrap();
    let lib = MemoryLibrary::new(&root);
    let anchor = provider_copy(&lib, "Anchor.md", b"anchor");
    let selected = provider_copy(&lib, "Selected.md", b"selected");
    let store = SyncStateStore::new(&root);
    let remote = remote();
    let preview = store
        .prepare_association(&db, "p", anchor, &remote, None)
        .unwrap();
    let digest = preview.digest().to_owned();
    let assoc = store
        .confirm_association(&db, preview, &remote, &digest)
        .unwrap();
    let plan = store
        .prepare_plan(&db, "p", assoc.revision(), &remote, &[selected])
        .unwrap();
    let digest = plan.digest().to_owned();

    let old = dir.path().join("original");
    fs::rename(&root, &old).unwrap();
    fs::create_dir(&root).unwrap();
    // Clone all private note state and sync evidence including keys into a
    // replacement directory. This is a deliberate fixture copy, not key access
    // outside the synthetic test directory. Root identity must still fail.
    for entry in fs::read_dir(&old).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            fs::copy(entry.path(), root.join(entry.file_name())).unwrap();
        }
    }
    let recreated = SyncStateStore::new(&root);
    assert!(recreated.association(&db, "p").is_err());
    assert!(recreated.confirm_plan(&db, plan, &remote, &digest).is_err());
    assert!(recreated.receipts(&db, "p").is_err());
}

#[cfg(feature = "authenticated-git")]
#[test]
fn malformed_ephemeral_credentials_and_scope_errors_are_sanitized_without_network() {
    use rescue_core::git_authenticated_transport::{
        GitReadCredentials, authorize_github_shallow_fetch,
    };
    let canary = "SYNTHETIC_CREDENTIAL_CANARY";
    let invalid = GitReadCredentials::new("fixture-user", format!("{canary}\nheader"));
    let error = invalid.err().expect("invalid token").to_string();
    assert!(!error.contains(canary));
    let creds = GitReadCredentials::new("fixture-user", canary.into()).unwrap();
    let result = authorize_github_shallow_fetch("owner", "repo", "main\n", "not-an-oid", creds);
    let error = result.err().expect("invalid scope").to_string();
    assert!(!error.contains(canary));
    // A valid grant can be constructed and discarded without network access.
    let creds = GitReadCredentials::new("fixture-user", canary.into()).unwrap();
    assert!(
        authorize_github_shallow_fetch("owner", "repo", "main", &"a".repeat(40), creds).is_ok()
    );
}

#[cfg(unix)]
#[test]
fn raw_index_match_ignores_executable_bit_changes_and_never_certifies_clean_checkout() {
    use rescue_core::{
        git_checkout_status::{CheckoutStatus, TrackedPathState, inspect_checkout},
        git_index::ObjectFormat,
    };
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "QA")
            .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
            .env("GIT_COMMITTER_NAME", "QA")
            .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
            .output()
            .unwrap();
        assert!(out.status.success(), "git fixture {:?}", args);
        out.stdout
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    git(&["config", "core.filemode", "true"]);
    let tracked = dir.path().join("Note.md");
    fs::write(&tracked, b"same raw bytes\n").unwrap();
    fs::set_permissions(&tracked, fs::Permissions::from_mode(0o644)).unwrap();
    git(&["add", "Note.md"]);
    git(&["commit", "-qm", "fixture"]);
    fs::set_permissions(&tracked, fs::Permissions::from_mode(0o755)).unwrap();
    // Real Git considers the worktree mode changed though blob bytes match.
    assert!(!git(&["status", "--porcelain"]).is_empty());
    let before = fs::read(dir.path().join(".git/index")).unwrap();
    let report = inspect_checkout(dir.path(), ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::Unknown);
    assert_eq!(
        report.tracked[0].state,
        TrackedPathState::RawBytesMatchIndex
    );
    assert_eq!(fs::read(dir.path().join(".git/index")).unwrap(), before);
}
