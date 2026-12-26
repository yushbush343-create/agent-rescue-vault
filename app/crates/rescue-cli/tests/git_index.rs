use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn git(repo: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "QA")
        .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
        .env("GIT_COMMITTER_NAME", "QA")
        .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
        .output()
        .expect("git fixture")
}
fn ok(repo: &Path, args: &[&str]) {
    let result = git(repo, args);
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}
fn run(index: &Path, format: &str) -> Output {
    let store = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store.path())
        .arg("inspect-git-index")
        .arg(index)
        .arg(format)
        .output()
        .unwrap()
}
fn fixture(format: &str, index_version: &str) -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    let p = repo.path();
    ok(
        p,
        &[
            "init",
            "-q",
            "-b",
            "main",
            &format!("--object-format={format}"),
        ],
    );
    ok(p, &["config", "index.version", index_version]);
    fs::create_dir(p.join("folder")).unwrap();
    fs::write(p.join("folder/note.md"), "# base\n").unwrap();
    fs::write(p.join("plain.md"), "<<<<<<< example\n").unwrap();
    ok(p, &["add", "."]);
    ok(p, &["commit", "-qm", "base"]);
    repo
}
fn conflict(repo: &Path) {
    ok(repo, &["checkout", "-qb", "other"]);
    fs::write(repo.join("folder/note.md"), "# remote\n").unwrap();
    ok(repo, &["commit", "-qam", "remote"]);
    ok(repo, &["checkout", "-q", "main"]);
    fs::write(repo.join("folder/note.md"), "# local\n").unwrap();
    ok(repo, &["commit", "-qam", "local"]);
    assert!(!git(repo, &["merge", "--no-edit", "other"]).status.success());
    assert!(!git(repo, &["ls-files", "--unmerged"]).stdout.is_empty());
}
#[test]
fn real_conflicts_are_reported_without_modifying_repository() {
    for (format, version) in [("sha1", "2"), ("sha1", "4"), ("sha256", "2")] {
        let repo = fixture(format, version);
        conflict(repo.path());
        let index = repo.path().join(".git/index");
        let before = fs::read(&index).unwrap();
        let working = fs::read(repo.path().join("folder/note.md")).unwrap();
        let result = run(&index, format);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(text.contains("1 unmerged path"), "{text}");
        assert!(text.contains("folder/note.md"), "{text}");
        assert!(text.contains("base, ours, theirs"), "{text}");
        assert!(!text.contains("plain.md"), "{text}");
        assert_eq!(fs::read(&index).unwrap(), before);
        assert_eq!(
            fs::read(repo.path().join("folder/note.md")).unwrap(),
            working
        );
    }
}
#[test]
fn staged_marker_text_does_not_mean_git_has_a_conflict() {
    let repo = fixture("sha1", "2");
    let result = run(&repo.path().join(".git/index"), "sha1");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("0 unmerged paths"), "{text}");
    assert!(!text.contains("plain.md"), "{text}");
}
#[test]
fn corrupt_wrong_hash_split_and_oversized_are_not_reported_as_clean() {
    let repo = fixture("sha1", "2");
    let index = repo.path().join(".git/index");
    assert!(!run(&index, "sha256").status.success());
    let mut bytes = fs::read(&index).unwrap();
    bytes[20] ^= 1;
    let corrupt = repo.path().join("corrupt");
    fs::write(&corrupt, bytes).unwrap();
    assert!(!run(&corrupt, "sha1").status.success());
    fs::write(&corrupt, vec![0; 2 * 1024 * 1024 + 1]).unwrap();
    assert!(!run(&corrupt, "sha1").status.success());
    ok(repo.path(), &["update-index", "--split-index"]);
    assert!(!run(&index, "sha1").status.success());
}
#[cfg(unix)]
#[test]
fn symlink_index_refused() {
    let repo = fixture("sha1", "2");
    let link = repo.path().join("index-link");
    std::os::unix::fs::symlink(repo.path().join(".git/index"), &link).unwrap();
    assert!(!run(&link, "sha1").status.success());
}
