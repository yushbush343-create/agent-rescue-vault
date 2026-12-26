#![cfg(any(target_os = "linux", target_os = "android"))]
//! Final release regression fixtures: historical checkout and atomic publication.
use rescue_core::{
    git_checkout_rehearsal::{CheckoutSelection, prepare_private_checkout},
    git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
    git_public_snapshot::VerifiedPublicGitSnapshot,
};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::tempdir;

fn git(repo: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("git")
        .current_dir(repo)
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
fn value(repo: &Path, args: &[&str]) -> String {
    String::from_utf8(git(repo, args, b""))
        .unwrap()
        .trim()
        .to_owned()
}
fn snapshot(repo: &Path) -> VerifiedPublicGitSnapshot {
    let oid = value(repo, &["rev-parse", "HEAD"]);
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
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, &response).unwrap(),
    )
    .unwrap();
    VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        "fixture-owner",
        "fixture-repo",
        "main",
        &oid,
    )
    .unwrap()
}
fn fixture(root: &Path) -> (PathBuf, VerifiedPublicGitSnapshot) {
    let repo = root.join("source-repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-qb", "main", "--object-format=sha1"], b"");
    fs::create_dir(repo.join("Docs")).unwrap();
    fs::create_dir(repo.join(".hidden")).unwrap();
    fs::write(repo.join("Docs/Note.md"), b"exact nested note\r\n").unwrap();
    fs::write(repo.join("Docs/Umñ.md"), "UTF-8 private note\n").unwrap();
    fs::write(repo.join("Other.md"), b"not selected\n").unwrap();
    fs::write(repo.join(".hidden/Hidden.md"), b"hidden private body\n").unwrap();
    fs::write(repo.join("config.txt"), b"do not copy\n").unwrap();
    git(&repo, &["add", "."], b"");
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "initial"],
        b"",
    );
    let snap = snapshot(&repo);
    (repo, snap)
}
fn private_parent(root: &Path) -> PathBuf {
    let parent = root.join("private");
    fs::create_dir(&parent).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    parent
}
fn selected<'a>(snap: &'a VerifiedPublicGitSnapshot, path: &'a str) -> CheckoutSelection<'a> {
    let note = snap
        .snapshot()
        .markdown()
        .iter()
        .find(|n| n.path() == path)
        .unwrap();
    CheckoutSelection {
        path,
        blob_id: note.object_id(),
    }
}

#[test]
fn competing_distinct_checkout_plans_publish_only_winning_manifest_and_bytes() {
    use std::sync::{Arc, Barrier};
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, snap) = fixture(root.path());
    let old = snap.source().commit_id().to_owned();
    let left = selected(&snap, "Docs/Note.md");
    let right = selected(&snap, "Docs/Umñ.md");
    let make = |selected| {
        let plan = prepare_private_checkout(&snap, &old, "race-distinct", &[selected]).unwrap();
        let digest = plan.digest().to_owned();
        plan.confirm(&digest).unwrap()
    };
    let first = make(left);
    let second = make(right);
    // The reviewed historical snapshot stays immutable after the source
    // checkout and HEAD change; output is deliberately not live sync.
    fs::write(repo.join("Docs/Note.md"), b"NEW LIVE SOURCE NOTE").unwrap();
    git(&repo, &["add", "Docs/Note.md"], b"");
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "later"],
        b"",
    );
    let new = value(&repo, &["rev-parse", "HEAD"]);
    assert_ne!(new, old);
    let index = fs::read(repo.join(".git/index")).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let a_barrier = barrier.clone();
    let a_parent = parent.clone();
    let a = std::thread::spawn(move || {
        a_barrier.wait();
        first.materialize(&a_parent)
    });
    let b_parent = parent.clone();
    let b = std::thread::spawn(move || {
        barrier.wait();
        second.materialize(&b_parent)
    });
    let outcomes = [a.join().unwrap(), b.join().unwrap()];
    let winners: Vec<_> = outcomes.iter().filter_map(|r| r.as_ref().ok()).collect();
    assert_eq!(winners.len(), 1);
    let winning = winners[0];
    let entries = winning.manifest().entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(winning.manifest().commit_id(), old);
    let output = parent.join("race-distinct");
    let expected = if entries[0].path() == left.path {
        assert!(!output.join(right.path).exists());
        b"exact nested note\r\n".as_slice()
    } else {
        assert_eq!(entries[0].path(), right.path);
        assert!(!output.join(left.path).exists());
        "UTF-8 private note\n".as_bytes()
    };
    assert_eq!(fs::read(output.join(entries[0].path())).unwrap(), expected);
    assert_eq!(fs::read_dir(output.join("Docs")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join(".agent-rescue-checkout.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["entries"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["entries"][0]["path"], entries[0].path());
    assert_eq!(manifest["entries"][0]["blob_id"], entries[0].blob_id());
    let metadata = manifest.to_string();
    for raw in [
        "NEW LIVE SOURCE NOTE",
        "exact nested note",
        "UTF-8 private note",
        repo.to_str().unwrap(),
    ] {
        assert!(!metadata.contains(raw));
    }
    assert_eq!(value(&repo, &["rev-parse", "HEAD"]), new);
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert_eq!(
        fs::read(repo.join("Docs/Note.md")).unwrap(),
        b"NEW LIVE SOURCE NOTE"
    );
    assert!(git(&repo, &["status", "--porcelain"], b"").is_empty());
}

#[test]
fn reject_real_case_alias_tree_before_any_checkout_plan_exists() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, _) = fixture(root.path());
    // True Git sibling aliases with different other components must not
    // become ambiguous on a case-insensitive destination.
    fs::create_dir(repo.join("docs")).unwrap();
    fs::write(repo.join("docs/Lower.md"), b"case alias private canary").unwrap();
    git(
        &repo,
        &["-c", "core.ignorecase=false", "add", "docs/Lower.md"],
        b"",
    );
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "case alias"],
        b"",
    );
    let oid = value(&repo, &["rev-parse", "HEAD"]);
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git(
        &repo,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    ));
    let req = prepare_shallow_branch_fetch(&ad, "main").unwrap();
    let response = git(
        &repo,
        &["upload-pack", "--stateless-rpc", "."],
        req.as_bytes(),
    );
    let decoded =
        decode_fetch_pack(&req, &verify_fetch_envelope(&req, &response).unwrap()).unwrap();
    assert!(
        VerifiedPublicGitSnapshot::from_local_snapshot(
            decoded,
            "fixture-owner",
            "fixture-repo",
            "main",
            &oid
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
    assert_eq!(
        fs::read(repo.join("docs/Lower.md")).unwrap(),
        b"case alias private canary"
    );
}
