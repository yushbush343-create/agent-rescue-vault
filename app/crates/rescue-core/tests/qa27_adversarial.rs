//! Independent tests crossing the integrated graph / private-state boundaries.
use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    git_fetch::{decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_remote::RemoteRefs,
    git_tree::validate_wanted_tree,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_library::MemoryLibrary,
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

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
        "git fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn git_text(repo: &Path, args: &[&str]) -> String {
    String::from_utf8(git(repo, args, None))
        .unwrap()
        .trim()
        .to_owned()
}

fn git_init(repo: &Path) {
    git(
        repo,
        &["init", "-q", "-b", "main", "--object-format=sha1"],
        None,
    );
}

fn decoded_graph(repo: &Path, pack: &[u8]) -> rescue_core::git_tree::VerifiedTreeSnapshot {
    let wanted = git_text(repo, &["rev-parse", "HEAD"]);
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [("main".to_owned(), wanted)].into(),
    };
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let mut response = b"0008NAK\n".to_vec();
    response.extend_from_slice(pack);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    validate_wanted_tree(&decoded).unwrap()
}

#[test]
fn genuine_ref_and_ofs_delta_history_resolves_only_current_tree_candidates() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git_init(repo);
    fs::create_dir(repo.join("Docs")).unwrap();
    // Build similar versions so Git itself chooses delta compression.
    let common: String = (0..200)
        .map(|n| format!("Record {n:04}: a uniquely numbered durable note entry {n:04}\n"))
        .collect();
    fs::write(repo.join("Removed.md"), "# Old note").unwrap();
    for n in 0..8 {
        let body = format!("# Revision {n}\n{common}");
        fs::write(repo.join("Docs/Note.md"), body).unwrap();
        if n == 7 {
            fs::remove_file(repo.join("Removed.md")).unwrap();
        }
        git(repo, &["add", "-A"], None);
        git(repo, &["commit", "-qm", &format!("revision {n}")], None);
    }
    let wanted = git_text(repo, &["rev-parse", "HEAD"]);
    let note_oid = git_text(repo, &["rev-parse", "HEAD:Docs/Note.md"]);
    let note_size = git_text(repo, &["cat-file", "-s", &note_oid])
        .parse::<usize>()
        .unwrap();
    for delta_switch in ["--no-delta-base-offset", "--delta-base-offset"] {
        let pack = git(
            repo,
            &[
                "pack-objects",
                "--stdout",
                "--revs",
                "--window=50",
                "--depth=10",
                delta_switch,
            ],
            Some(format!("{wanted}\n").as_bytes()),
        );
        // Independently ensure the fixture really contains a delta; this is
        // Git's own pack verification, not merely a named test case.
        let packed = String::from_utf8(git(repo, &["index-pack", "--stdin"], Some(&pack))).unwrap();
        let pack_id = packed.split_whitespace().last().unwrap();
        let idx = format!(".git/objects/pack/pack-{pack_id}.idx");
        let verified_by_git = git_text(repo, &["verify-pack", "-v", &idx]);
        assert!(
            verified_by_git.lines().any(|line| {
                let columns: Vec<_> = line.split_whitespace().collect();
                columns.len() == 7 && columns[0].len() == 40
            }),
            "fixture contains no genuine delta for {delta_switch}"
        );
        let graph = decoded_graph(repo, &pack);
        assert_eq!(graph.commit_id(), wanted);
        assert_eq!(graph.markdown().len(), 1);
        let note = &graph.markdown()[0];
        assert_eq!(note.path(), "Docs/Note.md");
        assert_eq!(note.object_id(), note_oid);
        assert_eq!(note.byte_count(), note_size);
        assert_eq!(graph.skipped_markdown_count(), 0);
    }
    assert!(git(repo, &["status", "--porcelain"], None).is_empty());
}

#[cfg(unix)]
#[test]
fn real_git_symlink_cannot_be_exposed_as_markdown_candidate() {
    let dir = tempfile::tempdir().unwrap();
    git_init(dir.path());
    let private = dir.path().join("outside.txt");
    fs::write(&private, "PRIVATE CANARY").unwrap();
    std::os::unix::fs::symlink("outside.txt", dir.path().join("Escape.md")).unwrap();
    git(dir.path(), &["add", "Escape.md"], None);
    git(dir.path(), &["commit", "-qm", "link fixture"], None);
    let wanted = git_text(dir.path(), &["rev-parse", "HEAD"]);
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [("main".to_owned(), wanted.clone())].into(),
    };
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let pack = git(
        dir.path(),
        &["pack-objects", "--stdout", "--revs"],
        Some(format!("{wanted}\n").as_bytes()),
    );
    let mut response = b"0008NAK\n".to_vec();
    response.extend(pack);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    assert!(validate_wanted_tree(&decoded).is_err());
    assert_eq!(fs::read_to_string(private).unwrap(), "PRIVATE CANARY");
}

fn project_fixture(database: &DatabaseStore) -> Project {
    let mut project = Project::new("project", "Project").unwrap();
    project.add_task("task", "Task").unwrap();
    project
        .register_agent("agent", "Agent", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    project.assign("task", "agent").unwrap();
    database.save(&project, None).unwrap()
}

fn linked_note(library: &MemoryLibrary, project_id: &str) -> u64 {
    let note = library.import(b"# Private note").unwrap().0;
    library
        .set_project_link(note, project_id, false, true)
        .unwrap();
    note
}

#[cfg(unix)]
#[test]
fn same_path_replaced_library_directory_cannot_replay_preview() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("memory");
    fs::create_dir(&root).unwrap();
    let database = DatabaseStore::new(dir.path().join("state"));
    let project = project_fixture(&database);
    let old_library = MemoryLibrary::new(&root);
    let note = linked_note(&old_library, project.id());
    let old_preview = ContextPreview::prepare_with_database(
        &database,
        &project,
        &old_library,
        "task",
        "agent",
        &[note],
    )
    .unwrap();
    // Preserve the original directory inode without deletion; recreate a
    // byte-identical library at its old path.
    fs::rename(&root, dir.path().join("original-library")).unwrap();
    fs::create_dir(&root).unwrap();
    let new_library = MemoryLibrary::new(&root);
    let copy = linked_note(&new_library, project.id());
    let new_preview = ContextPreview::prepare_with_database(
        &database,
        &project,
        &new_library,
        "task",
        "agent",
        &[copy],
    )
    .unwrap();
    assert_eq!(old_preview.as_str(), new_preview.as_str());
    assert!(
        old_preview
            .confirm(&project, &new_library, old_preview.digest())
            .is_err()
    );
    assert!(
        ContextReceiptStore::new(&root)
            .confirm_and_record_with_database(&old_preview, old_preview.digest(), &database)
            .is_err()
    );
    assert!(
        ContextReceiptStore::new(&root)
            .list_for_task("project", "task")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn split_state_receipt_refuses_stale_project_revision_and_preserves_history() {
    let dir = tempfile::tempdir().unwrap();
    let database = DatabaseStore::new(dir.path().join("state"));
    let project = project_fixture(&database);
    let library = MemoryLibrary::new(dir.path());
    let note = linked_note(&library, project.id());
    let preview = ContextPreview::prepare_with_database(
        &database,
        &project,
        &library,
        "task",
        "agent",
        &[note],
    )
    .unwrap();
    let receipts = ContextReceiptStore::new(dir.path());
    let (_, first) = receipts
        .confirm_and_record_with_database(&preview, preview.digest(), &database)
        .unwrap();
    let newer = database.save(&project, Some(project.revision())).unwrap();
    assert!(
        receipts
            .confirm_and_record_with_database(&preview, preview.digest(), &database)
            .is_err()
    );
    assert_eq!(
        receipts.list_for_task("project", "task").unwrap()[0].sequence(),
        first.sequence()
    );
    let fresh = ContextPreview::prepare_with_database(
        &database,
        &newer,
        &library,
        "task",
        "agent",
        &[note],
    )
    .unwrap();
    let (_, next) = receipts
        .confirm_and_record_with_database(&fresh, fresh.digest(), &database)
        .unwrap();
    assert_eq!(next.sequence(), first.sequence() + 1);
    assert!(!dir.path().join("project.json").exists());
}
