#![cfg(unix)]

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

use tempfile::tempdir;

fn git(repo: &Path, args: &[&str]) -> Output {
    let out = Command::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "QA")
        .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
        .env("GIT_COMMITTER_NAME", "QA")
        .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git fixture {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn git_value(repo: &Path, args: &[&str]) -> String {
    String::from_utf8(git(repo, args).stdout)
        .unwrap()
        .trim()
        .to_owned()
}

fn pack_fixture(repo: &Path, output: &Path) -> (String, String) {
    git(repo, &["add", "."]);
    git(
        repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "fixture"],
    );
    let oid = git_value(repo, &["rev-parse", "HEAD"]);
    let tree = git_value(repo, &["rev-parse", "HEAD^{tree}"]);
    let mut process = Command::new("git")
        .current_dir(repo)
        .args(["upload-pack", "--stateless-rpc", "."])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    process
        .stdin
        .take()
        .unwrap()
        .write_all(format!("0032want {oid}\n00000009done\n").as_bytes())
        .unwrap();
    let result = process.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::write(output, result.stdout).unwrap();
    (oid, tree)
}

fn inspect(store: &Path, response: &Path, oid: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args([
            "inspect-pack-tree-response",
            response.to_str().unwrap(),
            oid,
        ])
        .output()
        .unwrap()
}

#[test]
fn real_nested_git_snapshot_reports_bounded_safe_markdown_metadata_only() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let response = temp.path().join("response.bin");
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main", "--object-format=sha1"]);
    fs::create_dir(repo.join("Plans")).unwrap();
    fs::create_dir(repo.join(".hidden")).unwrap();
    fs::write(
        repo.join("Plans/Guide space.md"),
        b"Private text must not appear\n",
    )
    .unwrap();
    fs::write(repo.join(".hidden/Hidden.md"), b"private hidden body\n").unwrap();
    fs::write(repo.join("README.md"), b"Public heading\n").unwrap();
    fs::write(repo.join("data.bin"), b"\x00\xff").unwrap();
    let (oid, tree) = pack_fixture(&repo, &response);
    let before = fs::read(&response).unwrap();
    let result = inspect(&store, &response, &oid);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains(&format!("Selected commit: {oid}")));
    assert!(stdout.contains(&format!("Root tree: {tree}")));
    assert!(stdout.contains("Tree entries (including directories): 6"));
    assert!(stdout.contains("Eligible Markdown paths: 2"));
    assert!(stdout.contains("Skipped Markdown paths: 1"));
    assert!(stdout.contains("\"Plans/Guide space.md\""));
    assert!(stdout.contains("\"README.md\""));
    assert!(!stdout.contains("Private text"));
    assert!(!stdout.contains("Public heading"));
    assert!(!stdout.contains("Hidden.md"));
    assert!(!stdout.contains("data.bin"));
    assert!(!stdout.contains("qa@example.invalid"));
    assert_eq!(fs::read(&response).unwrap(), before);
    assert_eq!(
        fs::read(repo.join("Plans/Guide space.md")).unwrap(),
        b"Private text must not appear\n"
    );
    assert!(!store.exists());
}

#[test]
fn valid_pack_with_symlink_tree_fails_whole_inspection() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let response = temp.path().join("response.bin");
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main", "--object-format=sha1"]);
    fs::write(repo.join("Note.md"), b"safe data\n").unwrap();
    std::os::unix::fs::symlink("Note.md", repo.join("Link.md")).unwrap();
    let (oid, _) = pack_fixture(&repo, &response);
    let result = inspect(&store, &response, &oid);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("unsupported Git tree mode"));
    assert!(!store.exists());
}

#[test]
fn previews_only_first_twenty_sorted_paths_and_reports_remaining() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let response = temp.path().join("response.bin");
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main", "--object-format=sha1"]);
    for i in 0..24 {
        fs::write(repo.join(format!("Note {i:02}.md")), b"private\n").unwrap();
    }
    let (oid, _) = pack_fixture(&repo, &response);
    let result = inspect(&store, &response, &oid);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("Eligible Markdown paths: 24"));
    assert!(stdout.contains("\"Note 00.md\""));
    assert!(stdout.contains("\"Note 19.md\""));
    assert!(!stdout.contains("\"Note 20.md\""));
    assert!(!stdout.contains("\"Note 23.md\""));
    assert!(stdout.contains("4 additional Markdown paths not displayed"));
    assert!(!store.exists());
}

#[test]
fn malformed_public_tree_request_rejected_before_network() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let result = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(&store)
        .args([
            "inspect-public-tree",
            "owner",
            "repo",
            "main~1",
            "1111111111111111111111111111111111111111",
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid reviewed Git"));
    assert!(!store.exists());
}
