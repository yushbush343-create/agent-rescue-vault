//! Cross-boundary tests based on genuine Git objects. No remote network operations.
use rescue_core::{
    git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
    git_note_review::{GitNoteReview, GitNoteSelection},
    git_tree::validate_wanted_tree,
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
        "Git fixture failed: {}",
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

#[test]
fn shallow_marker_does_not_make_historical_or_unrelated_blobs_valid_selections() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(
        repo,
        &["init", "-q", "-b", "main", "--object-format=sha1"],
        None,
    );
    fs::write(repo.join("Note.md"), "# Historical CANARY").unwrap();
    git(repo, &["add", "Note.md"], None);
    git(repo, &["commit", "-qm", "old note"], None);
    let old_commit = git_text(repo, &["rev-parse", "HEAD"]);
    let old_tree = git_text(repo, &["rev-parse", "HEAD^{tree}"]);
    let old_blob = git_text(repo, &["rev-parse", "HEAD:Note.md"]);
    fs::write(repo.join("Note.md"), "# Current").unwrap();
    fs::write(repo.join("Other.md"), "# Other private CANARY").unwrap();
    git(repo, &["add", "-A"], None);
    git(repo, &["commit", "-qm", "update"], None);
    let tip = git_text(repo, &["rev-parse", "HEAD"]);
    let new_tree = git_text(repo, &["rev-parse", "HEAD^{tree}"]);
    let new_blob = git_text(repo, &["rev-parse", "HEAD:Note.md"]);
    let other_blob = git_text(repo, &["rev-parse", "HEAD:Other.md"]);
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git(
        repo,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        None,
    ));
    let request = prepare_shallow_branch_fetch(&ad, "main").unwrap();

    // Genuine depth-one server response omits the old blob and commit.
    let actual_response = git(
        repo,
        &["upload-pack", "--stateless-rpc", "."],
        Some(request.as_bytes()),
    );
    let actual = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, &actual_response).unwrap(),
    )
    .unwrap();
    assert!(actual.get(&old_commit).is_none());
    assert!(actual.get(&old_blob).is_none());

    // Malicious server fixture: a genuine Git pack containing only ONE commit
    // but extra historical tree/blob objects, plus a syntactically valid marker.
    // This exercises candidate reachability independently of shallow framing.
    let object_list =
        format!("{tip}\n{new_tree}\n{new_blob}\n{other_blob}\n{old_tree}\n{old_blob}\n");
    let pack = git(
        repo,
        &["pack-objects", "--stdout", "--window=0"],
        Some(object_list.as_bytes()),
    );
    let mut response = format!("0034shallow {tip}00000008NAK\n").into_bytes();
    response.extend(pack);
    let decoded = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, &response).unwrap(),
    )
    .unwrap();
    assert!(decoded.get(&old_blob).is_some());
    assert!(decoded.get(&old_tree).is_some());
    assert!(decoded.get(&old_commit).is_none());
    let graph = validate_wanted_tree(&decoded).unwrap();
    assert_eq!(graph.markdown().len(), 2);
    let selected = GitNoteSelection {
        owner: "fixture",
        repo: "local-pack",
        branch: "main",
        commit_id: &tip,
        path: "Note.md",
        blob_id: &new_blob,
    };
    for forged in [
        GitNoteSelection {
            blob_id: &old_blob,
            ..selected
        },
        GitNoteSelection {
            blob_id: &other_blob,
            ..selected
        },
        GitNoteSelection {
            commit_id: &old_commit,
            blob_id: &old_blob,
            ..selected
        },
        GitNoteSelection {
            path: "Missing.md",
            blob_id: &old_blob,
            ..selected
        },
    ] {
        assert!(GitNoteReview::prepare(&decoded, forged).is_err());
    }
    let review = GitNoteReview::prepare(&decoded, selected).unwrap();
    assert_eq!(review.body(), "# Current");
    let digest = review.digest().to_owned();
    let approved = review.confirm(&decoded, selected, &digest).unwrap();
    assert_eq!(approved.body(), "# Current");
    assert!(!approved.body().contains("CANARY"));
    assert!(git(repo, &["status", "--porcelain"], None).is_empty());
}

#[test]
fn depth_one_advertisement_does_not_accept_capability_like_text_in_branch_or_other_tokens() {
    let oid = "a".repeat(40);
    let envelope = |caps: &str| {
        let record = format!("{oid} refs/heads/shallow\0{caps}\n");
        let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
        ad.extend(format!("{:04x}{record}", record.len() + 4).bytes());
        ad.extend(b"0000");
        ad
    };
    for caps in [
        "agent=shallow",
        "shallow=1",
        "no-shallow",
        "deepen-since",
        "agent=shallow deepen-not",
    ] {
        assert!(prepare_shallow_branch_fetch(&envelope(caps), "shallow").is_err());
    }
    assert!(prepare_shallow_branch_fetch(&envelope("agent=fixture shallow"), "shallow").is_ok());
}

#[test]
fn offline_repository_labels_are_distinct_review_bindings_not_origin_credential() {
    let ad = include_bytes!("fixtures/upload-pack/advertisement.bin");
    let refs = rescue_core::git_remote::parse_advertisement(ad).unwrap();
    let req = rescue_core::git_fetch::prepare_branch_fetch(&refs, "main").unwrap();
    let pack = decode_fetch_pack(
        &req,
        &verify_fetch_envelope(&req, include_bytes!("fixtures/upload-pack/response.bin")).unwrap(),
    )
    .unwrap();
    let selected = GitNoteSelection {
        owner: "fixture",
        repo: "selected-repo",
        branch: "main",
        commit_id: req.object_id(),
        path: "Note.md",
        blob_id: "796e90dba6761fd6e44aed9b91fa535a6fb42872",
    };
    let altered_repo = GitNoteSelection {
        repo: "different-repo",
        ..selected
    };
    let review = GitNoteReview::prepare(&pack, selected).unwrap();
    let other = GitNoteReview::prepare(&pack, altered_repo).unwrap();
    assert_eq!(review.body(), other.body());
    let digest = review.digest().to_owned();
    assert_ne!(digest, other.digest());
    // The digest cannot be reused for a different supplied source label.
    assert!(other.confirm(&pack, altered_repo, &digest).is_err());
    // Object verification alone cannot establish the original network origin;
    // both labels above are arbitrary offline fixture observations.
}
