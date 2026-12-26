//! Cross-feature trust-boundary tests using a real Git fixture and local stores.
use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_note_review::{ApprovedGitNote, GitNoteOrigin, GitNoteSelection},
    git_public_snapshot::PublicGitNoteCandidate,
    git_tree::validate_wanted_tree,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_export::render_task_history,
    memory_library::{LibraryNote, MemoryLibrary},
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const NOTE_PATH: &str = "Review-Canary.md";
const BODY: &str = "# PRIVATE_BODY_CANARY_98462\nNever publish this selected note.\r\n";
const OWNER: &str = "caller-canary-owner";
const REPO: &str = "caller-canary-repo";

fn git(repo: &Path, args: &[&str], input: Option<&[u8]>) -> Vec<u8> {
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
    if let Some(input) = input {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "Git fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn fixture() -> (tempfile::TempDir, Vec<u8>, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    git(
        dir.path(),
        &["init", "-q", "-b", "main", "--object-format=sha1"],
        None,
    );
    fs::write(dir.path().join(NOTE_PATH), BODY).unwrap();
    fs::write(dir.path().join("Other.md"), "# Unselected body").unwrap();
    git(dir.path(), &["add", "-A"], None);
    git(dir.path(), &["commit", "-qm", "fixture"], None);
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git(
        dir.path(),
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        None,
    ));
    let req = prepare_shallow_branch_fetch(&ad, "main").unwrap();
    let response = git(
        dir.path(),
        &["upload-pack", "--stateless-rpc", "."],
        Some(req.as_bytes()),
    );
    (dir, ad, response)
}

fn read_pack(ad: &[u8], response: &[u8]) -> DecodedPack {
    let request = prepare_shallow_branch_fetch(ad, "main").unwrap();
    decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, response).unwrap(),
    )
    .unwrap()
}

fn approved_git(ad: &[u8], response: &[u8]) -> ApprovedGitNote {
    let pack = read_pack(ad, response);
    let graph = validate_wanted_tree(&pack).unwrap();
    let commit = pack.wanted_commit().to_owned();
    let candidate = graph
        .markdown()
        .iter()
        .find(|p| p.path() == NOTE_PATH)
        .unwrap();
    let blob = candidate.object_id().to_owned();
    let selection = GitNoteSelection {
        owner: OWNER,
        repo: REPO,
        branch: "main",
        commit_id: &commit,
        path: NOTE_PATH,
        blob_id: &blob,
    };
    let candidate = PublicGitNoteCandidate::from_local_snapshot(pack, selection).unwrap();
    assert_eq!(
        candidate.review().source().origin(),
        GitNoteOrigin::LocalSnapshot
    );
    assert_eq!(candidate.review().body(), BODY);
    let digest = candidate.review().digest().to_owned();
    let approved = candidate.confirm(&digest).unwrap();
    assert_eq!(approved.source().origin(), GitNoteOrigin::LocalSnapshot);
    approved
}

#[test]
fn valid_git_evidence_cannot_be_grafted_onto_manual_or_provider_copy() {
    let (_repo, ad, response) = fixture();
    let root = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(root.path());
    let manual = library
        .import_at_path(BODY.as_bytes(), Some(NOTE_PATH))
        .unwrap()
        .0;
    let provider = library
        .prepare_provider_import(
            "fixture.docs",
            "root:opaque",
            "document:opaque",
            NOTE_PATH,
            BODY.as_bytes(),
        )
        .unwrap();
    let provider = library.commit_provider_import(provider).unwrap().0;
    let git = library
        .import_approved_git_note(approved_git(&ad, &response))
        .unwrap()
        .0;
    assert_ne!(manual, provider);
    assert_ne!(git, manual);
    assert_ne!(git, provider);
    let file = root.path().join(".memory-library.json");
    let original = fs::read(&file).unwrap();
    let valid: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let evidence = valid["notes"][2]["git_evidence"].clone();
    for index in [0, 1] {
        let mut grafted = valid.clone();
        grafted["notes"][index]["git_evidence"] = evidence.clone();
        let bytes = serde_json::to_vec(&grafted).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(library.list().is_err());
        assert!(
            library
                .import_approved_git_note(approved_git(&ad, &response))
                .is_err()
        );
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
    fs::write(&file, original).unwrap();
    assert!(library.get(manual).unwrap().git_source().is_none());
    assert!(library.get(provider).unwrap().provider_verified());
    assert!(library.get(provider).unwrap().git_source().is_none());
    let valid_note = library.get(git).unwrap();
    assert!(valid_note.git_source().is_some());
    let deserialized: LibraryNote =
        serde_json::from_value(serde_json::to_value(&valid_note).unwrap()).unwrap();
    assert!(deserialized.git_source().is_none());
}

#[test]
fn actual_git_review_import_context_receipt_and_export_do_not_leak_body_metadata() {
    let (repo, ad, response) = fixture();
    let private = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(private.path());
    let database = DatabaseStore::new(private.path().join("state"));
    let mut project = Project::new("project", "Private project name").unwrap();
    project.add_task("task", "Private task name").unwrap();
    project
        .register_agent(
            "agent",
            "Private agent name",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
    project.assign("task", "agent").unwrap();
    let project = database.save(&project, None).unwrap();
    let imported = library
        .import_approved_git_note(approved_git(&ad, &response))
        .unwrap()
        .0;
    library
        .set_project_link(imported, "project", false, true)
        .unwrap();
    let preview = ContextPreview::prepare_with_database(
        &database,
        &project,
        &library,
        "task",
        "agent",
        &[imported],
    )
    .unwrap();
    let receipts = ContextReceiptStore::new(private.path());
    let (package, original) = receipts
        .confirm_and_record_with_database(&preview, preview.digest(), &database)
        .unwrap();
    let doc: serde_json::Value = serde_json::from_str(package.as_str()).unwrap();
    assert_eq!(doc["notes"][0]["body"], BODY);
    assert!(!package.as_str().contains("Unselected body"));
    // The approved artifact has body bytes; neither persistent receipt nor
    // public metadata-only history export may retain those or source labels.
    let receipt_snapshot =
        fs::read_to_string(private.path().join(".context-preparations.json")).unwrap();
    let export = render_task_history(&project).unwrap();
    for canary in [
        "PRIVATE_BODY_CANARY_98462",
        "Never publish this selected note",
        "Unselected body",
        OWNER,
        REPO,
        NOTE_PATH,
    ] {
        assert!(!receipt_snapshot.contains(canary));
        assert!(!export.as_str().contains(canary));
    }
    assert!(!export.as_str().contains(original.digest()));
    assert_eq!(
        fs::read_to_string(repo.path().join(NOTE_PATH)).unwrap(),
        BODY
    );
    assert!(git(repo.path(), &["status", "--porcelain"], None).is_empty());
    // A later reimported copy of the exact same Git content and source gets
    // a new note identity, and cannot revive the old receipt as authority.
    library.remove(imported).unwrap();
    let replacement = library
        .import_approved_git_note(approved_git(&ad, &response))
        .unwrap()
        .0;
    assert_ne!(replacement, imported);
    library
        .set_project_link(replacement, "project", false, true)
        .unwrap();
    assert!(
        receipts
            .confirm_and_record_with_database(&preview, preview.digest(), &database)
            .is_err()
    );
    assert_eq!(receipts.list_for_task("project", "task").unwrap().len(), 1);
    let fresh = ContextPreview::prepare_with_database(
        &database,
        &project,
        &library,
        "task",
        "agent",
        &[replacement],
    )
    .unwrap();
    let (_, next) = receipts
        .confirm_and_record_with_database(&fresh, fresh.digest(), &database)
        .unwrap();
    assert_ne!(next.digest(), original.digest());
    assert_eq!(next.sequence(), original.sequence() + 1);
}

#[test]
fn adding_or_relabelling_public_transport_origin_cannot_upgrade_local_evidence() {
    let (_repo, ad, response) = fixture();
    let root = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(root.path());
    let approved = approved_git(&ad, &response);
    assert_eq!(approved.source().origin(), GitNoteOrigin::LocalSnapshot);
    let id = lib.import_approved_git_note(approved).unwrap().0;
    let file = root.path().join(".memory-library.json");
    let original = fs::read(&file).unwrap();
    let key = root.path().join(".memory-git-key");
    let original_key = fs::read(&key).unwrap();
    let mut forged: serde_json::Value = serde_json::from_slice(&original).unwrap();
    forged["notes"][0]["git_evidence"]["source"]["origin"] =
        serde_json::to_value(GitNoteOrigin::PublicGitHubShallowFetch).unwrap();
    let modified = serde_json::to_vec(&forged).unwrap();
    fs::write(&file, &modified).unwrap();
    assert!(lib.list().is_err());
    assert!(
        lib.import_approved_git_note(approved_git(&ad, &response))
            .is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), modified);
    assert_eq!(fs::read(&key).unwrap(), original_key);
    fs::write(&file, original).unwrap();
    assert!(lib.get(id).unwrap().git_source().is_some());
}
