use rescue_core::{
    git_fetch::{DecodedPack, decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_note_review::{GitNoteReview, GitNoteSelection},
    git_remote::{RemoteRefs, parse_advertisement},
    git_tree::validate_wanted_tree,
};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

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

fn selection<'a>(pack: &'a DecodedPack, path: &'a str, blob: &'a str) -> GitNoteSelection<'a> {
    GitNoteSelection {
        owner: "fixture-owner",
        repo: "fixture-repo",
        branch: "main",
        commit_id: pack.wanted_commit(),
        path,
        blob_id: blob,
    }
}

#[test]
fn review_exact_selected_source_and_body_then_consume_without_import() {
    let pack = fixture();
    let source = selection(&pack, "Note.md", "796e90dba6761fd6e44aed9b91fa535a6fb42872");
    let review = GitNoteReview::prepare(&pack, source).unwrap();
    assert_eq!(review.body(), "fixture note\n");
    assert_eq!(review.source().owner(), "fixture-owner");
    assert_eq!(review.source().repo(), "fixture-repo");
    assert_eq!(review.source().branch(), "main");
    assert_eq!(review.source().commit_id(), pack.wanted_commit());
    assert_eq!(review.source().blob_id(), source.blob_id);
    assert_eq!(review.source().path(), "Note.md");
    let digest = review.digest().to_owned();
    let approved = review.confirm(&pack, source, &digest).unwrap();
    assert_eq!(approved.body(), "fixture note\n");
    assert_eq!(approved.source().path(), "Note.md");
    assert_eq!(approved.digest(), digest);
}

#[test]
fn stale_or_different_selection_digest_and_pack_are_rejected() {
    let pack = fixture();
    let selected = selection(&pack, "Note.md", "796e90dba6761fd6e44aed9b91fa535a6fb42872");
    for changed in [
        GitNoteSelection {
            owner: "other",
            ..selected
        },
        GitNoteSelection {
            repo: "other",
            ..selected
        },
        GitNoteSelection {
            branch: "other",
            ..selected
        },
        GitNoteSelection {
            path: "Other.md",
            ..selected
        },
        GitNoteSelection {
            commit_id: "1111111111111111111111111111111111111111",
            ..selected
        },
        GitNoteSelection {
            blob_id: "1111111111111111111111111111111111111111",
            ..selected
        },
    ] {
        let review = GitNoteReview::prepare(&pack, selected).unwrap();
        let digest = review.digest().to_owned();
        assert!(review.confirm(&pack, changed, &digest).is_err());
    }
    let review = GitNoteReview::prepare(&pack, selected).unwrap();
    assert!(review.confirm(&pack, selected, "wrong").is_err());
    let (_dir, nested) = nested_pack();
    let review = GitNoteReview::prepare(&pack, selected).unwrap();
    let digest = review.digest().to_owned();
    assert!(review.confirm(&nested, selected, &digest).is_err());
}

#[test]
fn unsupported_sources_and_paths_or_wrong_blob_cannot_prepare() {
    let pack = fixture();
    let selected = selection(&pack, "Note.md", "796e90dba6761fd6e44aed9b91fa535a6fb42872");
    for changed in [
        GitNoteSelection {
            owner: "../owner",
            ..selected
        },
        GitNoteSelection {
            repo: "https://host/a",
            ..selected
        },
        GitNoteSelection {
            branch: "../main",
            ..selected
        },
        GitNoteSelection {
            branch: "main\n",
            ..selected
        },
        GitNoteSelection {
            path: "../Note.md",
            ..selected
        },
        GitNoteSelection {
            path: ".git/Note.md",
            ..selected
        },
        GitNoteSelection {
            path: "note.md",
            ..selected
        },
        GitNoteSelection {
            blob_id: "b5723556a3cf941b97786d0f0b04477fb7c2a158",
            ..selected
        },
    ] {
        assert!(GitNoteReview::prepare(&pack, changed).is_err());
    }
}

fn nested_pack() -> (tempfile::TempDir, DecodedPack) {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}");
        output.stdout
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    git(&["config", "user.name", "Fixture"]);
    git(&["config", "user.email", "fixture@example.invalid"]);
    for folder in ["Docs", "Mirror", ".obsidian"] {
        fs::create_dir_all(dir.path().join(folder)).unwrap();
    }
    let text = "# Same body\nUntrusted \u{202e}data\\ literal\r\n";
    fs::write(dir.path().join("Docs/Note.md"), text).unwrap();
    fs::write(dir.path().join("Mirror/Note.md"), text).unwrap();
    fs::write(dir.path().join(".obsidian/Hidden.md"), "hidden").unwrap();
    fs::write(dir.path().join("Invalid.md"), [0xff]).unwrap();
    fs::write(dir.path().join("Other.txt"), text).unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "nested"]);
    let wanted = String::from_utf8(git(&["rev-parse", "HEAD"]))
        .unwrap()
        .trim()
        .to_owned();
    let mut child = Command::new("git")
        .current_dir(dir.path())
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
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [("main".into(), wanted)].into(),
    };
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    (dir, decode_fetch_pack(&request, &envelope).unwrap())
}

#[test]
fn real_nested_git_same_blob_at_two_paths_binds_review_to_exact_path() {
    let (_dir, pack) = nested_pack();
    let graph = validate_wanted_tree(&pack).unwrap();
    assert_eq!(graph.markdown().len(), 2);
    let blob = graph.markdown()[0].object_id();
    assert_eq!(blob, graph.markdown()[1].object_id());
    let a = selection(&pack, "Docs/Note.md", blob);
    let b = selection(&pack, "Mirror/Note.md", blob);
    let review_a = GitNoteReview::prepare(&pack, a).unwrap();
    let review_b = GitNoteReview::prepare(&pack, b).unwrap();
    assert_eq!(review_a.body(), review_b.body());
    assert_ne!(review_a.digest(), review_b.digest());
    let display = review_a.display_body();
    assert!(!display.contains('\u{202e}'));
    assert!(display.contains("\\u{202e}"));
    assert!(display.contains("\\\\ literal"));
    assert!(display.contains("\\u{d}"));
    let digest = review_a.digest().to_owned();
    assert!(review_a.confirm(&pack, b, &digest).is_err());
    for (path, contents) in [
        (".obsidian/Hidden.md", b"hidden".as_slice()),
        ("Invalid.md", &[0xff]),
        ("Other.txt", review_b.body().as_bytes()),
    ] {
        let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
        hasher.update(format!("blob {}\0", contents.len()).as_bytes());
        hasher.update(contents);
        let actual_blob = hasher.try_finalize().unwrap().to_string();
        assert!(pack.get(&actual_blob).is_some());
        assert!(GitNoteReview::prepare(&pack, selection(&pack, path, &actual_blob)).is_err());
    }
}

#[test]
fn exact_same_blob_and_commit_review_digests_differ_by_repo_or_branch() {
    let pack = fixture();
    let selected = selection(&pack, "Note.md", "796e90dba6761fd6e44aed9b91fa535a6fb42872");
    let original = GitNoteReview::prepare(&pack, selected).unwrap();
    assert_eq!(original.byte_count(), 13);
    assert_eq!(
        original.source().root_tree_id(),
        "b5723556a3cf941b97786d0f0b04477fb7c2a158"
    );
    for changed in [
        GitNoteSelection {
            owner: "another-owner",
            ..selected
        },
        GitNoteSelection {
            repo: "another-repo",
            ..selected
        },
        GitNoteSelection {
            branch: "other/branch",
            ..selected
        },
    ] {
        let distinct = GitNoteReview::prepare(&pack, changed).unwrap();
        assert_eq!(distinct.body(), original.body());
        assert_ne!(distinct.digest(), original.digest());
    }
}
