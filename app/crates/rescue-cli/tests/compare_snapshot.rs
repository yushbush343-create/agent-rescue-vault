#![cfg(unix)]

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

const BEFORE_AD: &[u8] =
    include_bytes!("../../rescue-core/tests/fixtures/upload-pack/compare-before-ad.bin");
const BEFORE_RESPONSE: &[u8] =
    include_bytes!("../../rescue-core/tests/fixtures/upload-pack/compare-before-response.bin");
const BEFORE_OID: &str =
    include_str!("../../rescue-core/tests/fixtures/upload-pack/compare-before-oid.txt");
const AFTER_AD: &[u8] =
    include_bytes!("../../rescue-core/tests/fixtures/upload-pack/compare-after-ad.bin");
const AFTER_RESPONSE: &[u8] =
    include_bytes!("../../rescue-core/tests/fixtures/upload-pack/compare-after-response.bin");
const AFTER_OID: &str =
    include_str!("../../rescue-core/tests/fixtures/upload-pack/compare-after-oid.txt");

struct Pair {
    ad: PathBuf,
    response: PathBuf,
    oid: String,
}
fn fixture(root: &Path, name: &str, ad: &[u8], response: &[u8], oid: &str) -> Pair {
    let ad_path = root.join(format!("{name}-ad.bin"));
    let response_path = root.join(format!("{name}-response.bin"));
    fs::write(&ad_path, ad).unwrap();
    fs::write(&response_path, response).unwrap();
    Pair {
        ad: ad_path,
        response: response_path,
        oid: oid.trim().to_owned(),
    }
}
fn run(store: &Path, before: &Pair, after: &Pair) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args([
            "compare-pack-shallow-snapshots",
            "fixture-owner",
            "fixture-repo",
            "main",
            before.ad.to_str().unwrap(),
            before.response.to_str().unwrap(),
            &before.oid,
            after.ad.to_str().unwrap(),
            after.response.to_str().unwrap(),
            &after.oid,
        ])
        .output()
        .unwrap()
}

#[test]
fn real_before_after_fixtures_report_exact_paths_counts_and_typed_local_origin() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let before = fixture(
        root.path(),
        "before",
        BEFORE_AD,
        BEFORE_RESPONSE,
        BEFORE_OID,
    );
    let after = fixture(root.path(), "after", AFTER_AD, AFTER_RESPONSE, AFTER_OID);
    let out = run(&store, &before, &after);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Origin: LocalSnapshot"));
    assert!(text.contains("not remote attestation"));
    assert!(text.contains("no ancestry proof"));
    assert!(text.contains(&format!("Before commit: {}", before.oid)));
    assert!(text.contains(&format!("After commit: {}", after.oid)));
    assert!(text.contains("Added: 1"));
    assert!(text.contains("Modified: 1"));
    assert!(text.contains("Deleted: 1"));
    assert!(text.contains("Unchanged: 1"));
    assert!(text.contains("BecameEligible: 1"));
    assert!(text.contains("BecameIneligible: 2"));
    assert!(text.contains("Before skipped Markdown paths: 2"));
    assert!(text.contains("After skipped Markdown paths: 2"));
    assert!(text.contains("\"Added.md\": Added"));
    assert!(text.contains("\"Deleted.md\": Deleted"));
    assert!(text.contains("\"Eligible.md\": BecameEligible"));
    assert!(text.contains("\"Folder.md\": BecameIneligible"));
    assert!(text.contains("\"Ineligible.md\": BecameIneligible"));
    assert!(text.contains("\"Modified.md\": Modified"));
    assert!(text.contains("\"Unchanged.md\": Unchanged"));
    assert!(text.contains("f6238cacde9151e1ce504de0b739798020842b98"));
    assert!(text.contains("c64b087e1da2ddf6e48b12817c98940b86f94a65"));
    assert!(!text.contains("Hidden.md"));
    assert!(!text.contains("fixture@example.invalid"));
    assert_eq!(fs::read(&before.ad).unwrap(), BEFORE_AD);
    assert_eq!(fs::read(&before.response).unwrap(), BEFORE_RESPONSE);
    assert_eq!(fs::read(&after.ad).unwrap(), AFTER_AD);
    assert_eq!(fs::read(&after.response).unwrap(), AFTER_RESPONSE);
    assert!(!store.exists());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 4);
}

#[test]
fn wrong_tips_missing_files_symlink_and_wrong_response_never_report_partial_comparison() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let before = fixture(
        root.path(),
        "before",
        BEFORE_AD,
        BEFORE_RESPONSE,
        BEFORE_OID,
    );
    let mut after = fixture(root.path(), "after", AFTER_AD, AFTER_RESPONSE, AFTER_OID);
    after.oid = "1111111111111111111111111111111111111111".to_owned();
    let out = run(&store, &before, &after);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("review"));
    after.oid = AFTER_OID.trim().to_owned();
    fs::write(&after.response, BEFORE_RESPONSE).unwrap();
    let out = run(&store, &before, &after);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("shallow boundary"));
    fs::remove_file(&after.response).unwrap();
    let out = run(&store, &before, &after);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    std::os::unix::fs::symlink(&before.response, &after.response).unwrap();
    let out = run(&store, &before, &after);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("symlink"));
    assert!(!store.exists());
}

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
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn real_git_pair(repo: &Path, root: &Path, name: &str) -> Pair {
    git(repo, &["add", "."], b"");
    git(
        repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "fixture"],
        b"",
    );
    let oid = String::from_utf8(git(repo, &["rev-parse", "HEAD"], b"")).unwrap();
    let oid = oid.trim();
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git(
        repo,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    ));
    let request = format!("003awant {oid} shallow\n000ddeepen 1\n00000009done\n");
    let response = git(
        repo,
        &["upload-pack", "--stateless-rpc", "."],
        request.as_bytes(),
    );
    fixture(root, name, &ad, &response, oid)
}

#[test]
fn valid_pack_with_unsafe_tree_rejects_entire_comparison() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let before = fixture(
        root.path(),
        "before",
        BEFORE_AD,
        BEFORE_RESPONSE,
        BEFORE_OID,
    );
    let repo = root.path().join("unsafe-repo");
    fs::create_dir(&repo).unwrap();
    git(
        &repo,
        &["init", "-q", "-b", "main", "--object-format=sha1"],
        b"",
    );
    fs::write(repo.join("Note.md"), b"private note\n").unwrap();
    std::os::unix::fs::symlink("Note.md", repo.join("Link.md")).unwrap();
    let after = real_git_pair(&repo, root.path(), "after");
    let out = run(&store, &before, &after);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unsupported Git tree mode"));
    assert!(!store.exists());
}

#[test]
fn preview_is_capped_at_twenty_paths_and_full_counts_are_retained() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let repo = root.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(
        &repo,
        &["init", "-q", "-b", "main", "--object-format=sha1"],
        b"",
    );
    for i in 0..24 {
        fs::write(
            repo.join(format!("Note{i:02}.md")),
            b"private before body\n",
        )
        .unwrap();
    }
    let before = real_git_pair(&repo, root.path(), "before");
    for i in 0..24 {
        fs::write(repo.join(format!("Note{i:02}.md")), b"private after body\n").unwrap();
    }
    let after = real_git_pair(&repo, root.path(), "after");
    let out = run(&store, &before, &after);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Modified: 24"));
    assert!(text.contains("\"Note00.md\": Modified"));
    assert!(text.contains("\"Note19.md\": Modified"));
    assert!(!text.contains("\"Note20.md\""));
    assert!(text.contains("4 additional comparison paths not displayed"));
    assert!(!text.contains("private before body"));
    assert!(!text.contains("private after body"));
    assert!(!store.exists());
}
