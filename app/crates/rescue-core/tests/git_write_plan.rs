use rescue_core::{
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_write_plan::{
        GitCommitReview, GitNoteWriteSelection, GitWriteLease, GitWriteObjectKind,
        prepare_git_note_write_plan,
    },
    memory_library::MAX_NOTE_BYTES,
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn git(dir: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .env_remove("GIT_PROTOCOL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
fn git_string(dir: &Path, args: &[&str]) -> String {
    String::from_utf8(git(dir, args, b""))
        .unwrap()
        .trim()
        .to_owned()
}
struct Fixture {
    dir: tempfile::TempDir,
    pack: DecodedPack,
    tip: String,
    blob: String,
    root: String,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(
            repo,
            &["init", "-q", "--object-format=sha1", "-b", "main"],
            b"",
        );
        fs::create_dir(repo.join("Docs")).unwrap();
        fs::write(repo.join("Docs/Note.md"), b"previous note\n").unwrap();
        fs::write(repo.join("Docs/Other.md"), b"other note\n").unwrap();
        fs::write(repo.join("Top.md"), b"top note\n").unwrap();
        git(repo, &["add", "-A"], b"");
        git(repo, &["commit", "-qm", "fixture"], b"");
        let tip = git_string(repo, &["rev-parse", "HEAD"]);
        let blob = git_string(repo, &["rev-parse", "HEAD:Docs/Note.md"]);
        let root = git_string(repo, &["rev-parse", "HEAD^{tree}"]);
        let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
        ad.extend(git(
            repo,
            &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
            b"",
        ));
        let request = prepare_shallow_branch_fetch(&ad, "main").unwrap();
        let response = git(
            repo,
            &["upload-pack", "--stateless-rpc", "."],
            request.as_bytes(),
        );
        let envelope = verify_fetch_envelope(&request, &response).unwrap();
        let pack = decode_fetch_pack(&request, &envelope).unwrap();
        Self {
            dir,
            pack,
            tip,
            blob,
            root,
        }
    }
    fn selection(&self) -> GitNoteWriteSelection<'_> {
        GitNoteWriteSelection {
            owner: "fixture-owner",
            repo: "fixture-repo",
            branch: "main",
            reviewed_old_commit: &self.tip,
            path: "Docs/Note.md",
            reviewed_old_blob: &self.blob,
        }
    }
    fn lease(&self) -> GitWriteLease<'_> {
        GitWriteLease {
            owner: "fixture-owner",
            repo: "fixture-repo",
            branch: "main",
            observed_tip: &self.tip,
        }
    }
}
fn commit_review() -> GitCommitReview<'static> {
    GitCommitReview {
        author_name: "Fixture Writer",
        author_email: "writer@example.invalid",
        unix_seconds: 1700000000,
        timezone: "+0000",
        message: "Review one note",
    }
}

#[test]
fn real_git_validates_single_note_commit_ancestor_trees_and_nonforce_intent() {
    let fixture = Fixture::new();
    let body = "updated exact note\r\n";
    let plan =
        prepare_git_note_write_plan(&fixture.pack, fixture.selection(), body, commit_review())
            .unwrap();
    assert_eq!(plan.root_before(), fixture.root);
    assert_eq!(plan.path(), "Docs/Note.md");
    assert_eq!(plan.old_blob_id(), fixture.blob);
    assert_eq!(plan.replacement_body(), body);
    assert_eq!(plan.objects().len(), 4); // blob + selected directory tree + root + commit
    assert_eq!(plan.objects()[0].kind(), GitWriteObjectKind::Blob);
    assert_eq!(
        plan.objects().last().unwrap().kind(),
        GitWriteObjectKind::Commit
    );
    let duplicate =
        prepare_git_note_write_plan(&fixture.pack, fixture.selection(), body, commit_review())
            .unwrap();
    assert_eq!(duplicate.digest(), plan.digest());
    assert_eq!(duplicate.intent().new_oid(), plan.intent().new_oid());
    let digest = plan.digest().to_owned();
    let approved = plan.confirm(&digest, fixture.lease()).unwrap();
    let intent = approved.intent();
    assert_eq!(intent.reference(), "refs/heads/main");
    assert_eq!(intent.old_oid(), fixture.tip);
    assert_ne!(intent.new_oid(), fixture.tip);
    assert!(!intent.force() && !intent.delete() && !intent.create());
    let serialized = serde_json::to_value(intent).unwrap();
    assert_eq!(serialized["old_oid"], fixture.tip);
    assert_eq!(serialized["new_oid"], intent.new_oid());
    assert_eq!(serialized["force"], false);
    assert_eq!(serialized["delete"], false);
    assert_eq!(serialized["create"], false);
    assert!(!serialized.to_string().contains(body));

    // Write only the generated objects to the temporary Git fixture. Git's
    // own canonical object hash, parser and tree diff prove exact replacement.
    for object in approved.objects() {
        let output = git(
            fixture.dir.path(),
            &["hash-object", "-w", "-t", object.kind().as_str(), "--stdin"],
            object.as_bytes(),
        );
        assert_eq!(
            std::str::from_utf8(&output).unwrap().trim(),
            object.object_id()
        );
    }
    let commit_body = git(
        fixture.dir.path(),
        &["cat-file", "-p", intent.new_oid()],
        b"",
    );
    let commit_body = std::str::from_utf8(&commit_body).unwrap();
    let parents: Vec<_> = commit_body
        .lines()
        .filter(|line| line.starts_with("parent "))
        .collect();
    assert_eq!(parents, [format!("parent {}", fixture.tip)]);
    assert!(commit_body.ends_with("\n\nReview one note\n"));
    assert_eq!(
        git_string(
            fixture.dir.path(),
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "-r",
                &fixture.tip,
                intent.new_oid()
            ]
        ),
        "Docs/Note.md"
    );
    let spec = format!("{}:Docs/Note.md", intent.new_oid());
    assert_eq!(
        git(fixture.dir.path(), &["show", &spec], b""),
        body.as_bytes()
    );
    let spec = format!("{}:Docs/Other.md", intent.new_oid());
    assert_eq!(
        git(fixture.dir.path(), &["show", &spec], b""),
        b"other note\n"
    );
    assert_eq!(
        git_string(fixture.dir.path(), &["rev-parse", "HEAD"]),
        fixture.tip
    );
    assert!(git(fixture.dir.path(), &["status", "--porcelain"], b"").is_empty());
}

#[test]
fn exact_reviewed_selection_and_lease_reject_stale_or_unsafe_changes() {
    let fixture = Fixture::new();
    let selection = fixture.selection();
    let body = "new note";
    for changed in [
        GitNoteWriteSelection {
            owner: "../owner",
            ..selection
        },
        GitNoteWriteSelection {
            repo: "ghp_fixture",
            ..selection
        },
        GitNoteWriteSelection {
            branch: "main~1",
            ..selection
        },
        GitNoteWriteSelection {
            branch: "topic/github_pat_fixture",
            ..selection
        },
        GitNoteWriteSelection {
            reviewed_old_commit: "1111111111111111111111111111111111111111",
            ..selection
        },
        GitNoteWriteSelection {
            reviewed_old_blob: "1111111111111111111111111111111111111111",
            ..selection
        },
        GitNoteWriteSelection {
            path: "Docs/Missing.md",
            ..selection
        },
        GitNoteWriteSelection {
            path: "../Note.md",
            ..selection
        },
        GitNoteWriteSelection {
            path: "Docs/Other.md",
            ..selection
        },
    ] {
        assert!(
            prepare_git_note_write_plan(&fixture.pack, changed, body, commit_review()).is_err()
        );
    }
    for changed in [
        GitWriteLease {
            owner: "other-owner",
            ..fixture.lease()
        },
        GitWriteLease {
            repo: "other-repo",
            ..fixture.lease()
        },
        GitWriteLease {
            branch: "other-branch",
            ..fixture.lease()
        },
        GitWriteLease {
            observed_tip: "1111111111111111111111111111111111111111",
            ..fixture.lease()
        },
        GitWriteLease {
            observed_tip: "0000000000000000000000000000000000000000",
            ..fixture.lease()
        },
    ] {
        let plan =
            prepare_git_note_write_plan(&fixture.pack, selection, body, commit_review()).unwrap();
        let digest = plan.digest().to_owned();
        assert!(plan.confirm(&digest, changed).is_err());
    }
    let plan =
        prepare_git_note_write_plan(&fixture.pack, selection, body, commit_review()).unwrap();
    assert!(plan.confirm("wrong digest", fixture.lease()).is_err());
}

#[test]
fn invalid_body_commit_metadata_noop_and_digest_changes() {
    let fixture = Fixture::new();
    let selected = fixture.selection();
    for body in ["", "\t\n", "bad\0text", "previous note\n"] {
        assert!(
            prepare_git_note_write_plan(&fixture.pack, selected, body, commit_review()).is_err()
        );
    }
    assert!(
        prepare_git_note_write_plan(
            &fixture.pack,
            selected,
            &"a".repeat(MAX_NOTE_BYTES + 1),
            commit_review()
        )
        .is_err()
    );
    let good = commit_review();
    for bad in [
        GitCommitReview {
            author_name: "Writer\nparent forged",
            ..good
        },
        GitCommitReview {
            author_name: "Writer <forged>",
            ..good
        },
        GitCommitReview {
            author_email: "writer@example.invalid>\n",
            ..good
        },
        GitCommitReview {
            author_email: "",
            ..good
        },
        GitCommitReview {
            unix_seconds: -1,
            ..good
        },
        GitCommitReview {
            timezone: "+9999",
            ..good
        },
        GitCommitReview {
            message: "",
            ..good
        },
        GitCommitReview {
            message: "bad\0message",
            ..good
        },
    ] {
        assert!(prepare_git_note_write_plan(&fixture.pack, selected, "new note", bad).is_err());
    }
    let first = prepare_git_note_write_plan(&fixture.pack, selected, "new note", good).unwrap();
    let changed = prepare_git_note_write_plan(
        &fixture.pack,
        selected,
        "new note",
        GitCommitReview {
            message: "Other reviewed message",
            ..good
        },
    )
    .unwrap();
    assert_ne!(first.intent().new_oid(), changed.intent().new_oid());
    assert_ne!(first.digest(), changed.digest());
}
