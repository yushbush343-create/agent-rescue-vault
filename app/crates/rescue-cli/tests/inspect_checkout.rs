#![cfg(unix)]

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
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
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
fn invoke(store: &Path, repo: &Path, format: &str, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .arg("inspect-git-checkout")
        .arg(repo)
        .arg(format)
        .args(options)
        .output()
        .unwrap()
}
fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn fixture(path: &Path, format: &str) {
    fs::create_dir(path).unwrap();
    git(
        path,
        &["init", "-qb", "main", &format!("--object-format={format}")],
    );
    fs::create_dir(path.join("Private")).unwrap();
    fs::write(path.join("Private/Note.md"), b"private note body\n").unwrap();
    fs::write(path.join("Other.md"), b"other body\n").unwrap();
    git(path, &["add", "."]);
    git(
        path,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "base"],
    );
}

#[test]
fn default_only_counts_never_claims_clean_or_discloses_private_paths() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let repo = root.path().join("private-checkout");
    fixture(&repo, "sha1");
    let index = fs::read(repo.join(".git/index")).unwrap();
    let head = fs::read(repo.join(".git/HEAD")).unwrap();
    let text = success(invoke(&store, &repo, "sha1", &[]));
    assert!(text.contains("Observation: Unknown"));
    assert!(text.contains("Raw bytes matching index: 2"));
    assert!(text.contains("not complete Git status or remote verification"));
    assert!(text.contains("staged, untracked, mode and filters not checked"));
    assert!(!text.contains("Private/Note.md"));
    assert!(!text.contains("Other.md"));
    assert!(!text.contains("private note body"));
    assert!(!text.contains("private-checkout"));
    assert!(!text.contains("clean"));
    assert!(!store.exists());
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(repo.join(".git/HEAD")).unwrap(), head);
}

#[test]
fn actual_raw_modification_missing_and_unknown_paths_are_counted_and_opt_in_quoted() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let repo = root.path().join("repo");
    fixture(&repo, "sha256");
    fs::write(repo.join("Private/Note.md"), b"changed body\n").unwrap();
    fs::remove_file(repo.join("Other.md")).unwrap();
    let text = success(invoke(&store, &repo, "sha256", &["--show-paths"]));
    assert!(text.contains("Observation: TrackedDifferenceObserved"));
    assert!(text.contains("Raw bytes differing from index: 1"));
    assert!(text.contains("Tracked paths missing: 1"));
    assert!(text.contains("\"Private/Note.md\": RawBytesDifferFromIndex"));
    assert!(text.contains("\"Other.md\": Missing"));
    assert!(!text.contains("changed body"));
    std::os::unix::fs::symlink("Private/Note.md", repo.join("Other.md")).unwrap();
    let text = success(invoke(&store, &repo, "sha256", &["--show-paths"]));
    assert!(text.contains("Tracked paths unknown: 1"));
    assert!(text.contains("\"Other.md\": Unknown"));
    assert!(!text.contains("changed body"));
    assert!(!store.exists());
    assert_eq!(
        fs::read(repo.join("Private/Note.md")).unwrap(),
        b"changed body\n"
    );
}

#[test]
fn real_index_conflicts_counted_and_stages_only_shown_on_request() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let repo = root.path().join("repo");
    fixture(&repo, "sha1");
    git(&repo, &["checkout", "-qb", "second"]);
    fs::write(repo.join("Other.md"), b"remote body\n").unwrap();
    git(&repo, &["commit", "-qam", "remote"]);
    git(&repo, &["checkout", "-q", "main"]);
    fs::write(repo.join("Other.md"), b"local body\n").unwrap();
    git(&repo, &["commit", "-qam", "local"]);
    let merge = Command::new("git")
        .current_dir(&repo)
        .args(["merge", "--no-edit", "second"])
        .env("GIT_AUTHOR_NAME", "QA")
        .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
        .env("GIT_COMMITTER_NAME", "QA")
        .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let index = fs::read(repo.join(".git/index")).unwrap();
    let text = success(invoke(&store, &repo, "sha1", &[]));
    assert!(text.contains("Observation: IndexConflictObserved"));
    assert!(text.contains("Index conflict paths: 1"));
    assert!(!text.contains("Other.md"));
    let preview = success(invoke(&store, &repo, "sha1", &["--show-paths"]));
    assert!(preview.contains("\"Other.md\": conflict; base=true, ours=true, theirs=true"));
    assert!(!preview.contains("remote body"));
    assert!(!preview.contains("local body"));
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert!(!store.exists());
}

#[test]
fn preview_capped_and_invalid_options_or_invalid_checkout_fail_without_success_output() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let repo = root.path().join("repo");
    fixture(&repo, "sha1");
    for i in 0..24 {
        fs::write(repo.join(format!("A{i:02}.md")), b"body\n").unwrap();
    }
    git(&repo, &["add", "."]);
    let preview = success(invoke(&store, &repo, "sha1", &["--show-paths"]));
    assert!(preview.contains("Raw bytes matching index: 26"));
    assert!(preview.contains("\"A00.md\""));
    assert!(preview.contains("\"A19.md\""));
    assert!(!preview.contains("\"A20.md\""));
    assert!(preview.contains("6 additional checkout paths not displayed"));
    for (format, options) in [
        ("wrong", &[][..]),
        ("sha1", &["--unexpected"][..]),
        ("sha256", &[][..]),
    ] {
        let out = invoke(&store, &repo, format, options);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    let out = invoke(&store, root.path(), "sha1", &[]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(!store.exists());
}
