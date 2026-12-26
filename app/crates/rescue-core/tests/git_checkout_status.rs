#![cfg(unix)]

use rescue_core::{
    git_checkout_status::{CheckoutStatus, TrackedPathState, inspect_checkout},
    git_index::ObjectFormat,
};
use std::{fs, path::Path, process::Command};
use tempfile::{TempDir, tempdir};

fn git(repo: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&output.stdout).into_owned()
}
fn fixture(format: &str) -> TempDir {
    let temp = tempdir().unwrap();
    let p = temp.path();
    git(
        p,
        &[
            "init",
            "-q",
            "-b",
            "main",
            &format!("--object-format={format}"),
        ],
    );
    fs::create_dir(p.join("Folder")).unwrap();
    fs::write(p.join("Folder/Note.md"), b"note\n").unwrap();
    fs::write(p.join("Other.md"), b"other\n").unwrap();
    git(p, &["add", "."]);
    git(p, &["-c", "commit.gpgsign=false", "commit", "-qm", "base"]);
    temp
}

#[test]
fn tracked_raw_bytes_match_without_claiming_clean_and_detect_edits_and_missing_paths() {
    let repo = fixture("sha1");
    let p = repo.path();
    let index_before = fs::read(p.join(".git/index")).unwrap();
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::Unknown);
    assert_eq!(report.tracked.len(), 2);
    assert!(
        report
            .tracked
            .iter()
            .all(|row| row.state == TrackedPathState::RawBytesMatchIndex)
    );
    fs::write(p.join("Folder/Note.md"), b"changed\n").unwrap();
    fs::remove_file(p.join("Other.md")).unwrap();
    fs::write(p.join("Untracked.md"), b"untracked\n").unwrap();
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::TrackedDifferenceObserved);
    assert_eq!(report.tracked[0].path, "Folder/Note.md");
    assert_eq!(
        report.tracked[0].state,
        TrackedPathState::RawBytesDifferFromIndex
    );
    assert_eq!(report.tracked[1].state, TrackedPathState::Missing);
    assert_eq!(fs::read(p.join(".git/index")).unwrap(), index_before);
    assert_eq!(fs::read(p.join("Folder/Note.md")).unwrap(), b"changed\n");
    assert!(!p.join("Other.md").exists());
}

#[test]
fn staged_changes_and_untracked_files_are_never_falsely_clean() {
    let repo = fixture("sha1");
    let p = repo.path();
    fs::write(p.join("Folder/Note.md"), b"staged\n").unwrap();
    git(p, &["add", "Folder/Note.md"]);
    fs::write(p.join("Untracked.md"), b"untracked\n").unwrap();
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::Unknown);
    assert!(
        report
            .tracked
            .iter()
            .all(|row| row.state == TrackedPathState::RawBytesMatchIndex)
    );
}

#[test]
fn sha256_and_index_v4_supported_and_conflict_stages_are_explicit() {
    let sha = fixture("sha256");
    git(sha.path(), &["update-index", "--index-version", "4"]);
    let report = inspect_checkout(sha.path(), ObjectFormat::Sha256).unwrap();
    assert_eq!(report.tracked.len(), 2);
    assert!(
        report
            .tracked
            .iter()
            .all(|row| row.state == TrackedPathState::RawBytesMatchIndex)
    );
    let repo = fixture("sha1");
    let p = repo.path();
    git(p, &["checkout", "-qb", "second"]);
    fs::write(p.join("Other.md"), b"remote\n").unwrap();
    git(p, &["commit", "-qam", "remote"]);
    git(p, &["checkout", "-q", "main"]);
    fs::write(p.join("Other.md"), b"local\n").unwrap();
    git(p, &["commit", "-qam", "local"]);
    let merge = Command::new("git")
        .current_dir(p)
        .args(["merge", "--no-edit", "second"])
        .env("GIT_AUTHOR_NAME", "QA")
        .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
        .env("GIT_COMMITTER_NAME", "QA")
        .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::IndexConflictObserved);
    assert_eq!(report.conflicts[0].path, "Other.md");
    assert!(report.conflicts[0].base && report.conflicts[0].ours && report.conflicts[0].theirs);
}

#[test]
fn no_follow_nested_paths_fifo_and_oversized_files_are_unknown() {
    use std::os::unix::fs::symlink;
    let repo = fixture("sha1");
    let external = tempdir().unwrap();
    let p = repo.path();
    fs::write(external.path().join("Note.md"), b"note\n").unwrap();
    fs::remove_file(p.join("Folder/Note.md")).unwrap();
    fs::remove_dir(p.join("Folder")).unwrap();
    symlink(external.path(), p.join("Folder")).unwrap();
    fs::remove_file(p.join("Other.md")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(p.join("Other.md"))
            .status()
            .unwrap()
            .success()
    );
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::Unknown);
    assert!(
        report
            .tracked
            .iter()
            .all(|r| r.state == TrackedPathState::Unknown)
    );
    fs::remove_file(p.join("Other.md")).unwrap();
    fs::write(p.join("Other.md"), vec![0; 2 * 1024 * 1024 + 1]).unwrap();
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.tracked[1].state, TrackedPathState::Unknown);
    assert_eq!(
        fs::read(external.path().join("Note.md")).unwrap(),
        b"note\n"
    );
}

#[test]
fn refuses_gitfile_symlink_index_corruption_and_wrong_object_format() {
    use std::os::unix::fs::symlink;
    let repo = fixture("sha1");
    let p = repo.path();
    assert!(inspect_checkout(p, ObjectFormat::Sha256).is_err());
    let index = p.join(".git/index");
    let mut raw = fs::read(&index).unwrap();
    raw[20] ^= 1;
    fs::write(&index, &raw).unwrap();
    assert!(inspect_checkout(p, ObjectFormat::Sha1).is_err());
    fs::remove_file(&index).unwrap();
    symlink("/dev/null", &index).unwrap();
    assert!(inspect_checkout(p, ObjectFormat::Sha1).is_err());
    let fake = tempdir().unwrap();
    fs::write(fake.path().join(".git"), b"gitdir: /unused\n").unwrap();
    assert!(inspect_checkout(fake.path(), ObjectFormat::Sha1).is_err());
}

#[test]
fn raw_byte_difference_is_not_git_porcelain_and_no_config_commands_run() {
    let repo = fixture("sha1");
    let p = repo.path();
    fs::write(p.join(".gitattributes"), b"*.md text eol=crlf\n").unwrap();
    git(p, &["add", ".gitattributes"]);
    git(p, &["commit", "-qm", "attributes"]);
    fs::write(p.join("Folder/Note.md"), b"note\r\n").unwrap();
    let normalized_oid = git(
        p,
        &["hash-object", "--path=Folder/Note.md", "Folder/Note.md"],
    );
    let index_oid = git(p, &["rev-parse", ":Folder/Note.md"]);
    assert_eq!(normalized_oid.trim(), index_oid.trim());
    // A configured fsmonitor is never launched by our read-only observer.
    // It is intentionally an inert test fixture, not trusted configuration.
    fs::write(p.join("watch.sh"), b"#!/bin/sh\ntouch SHOULD-NOT-EXIST\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p.join("watch.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    git(p, &["config", "core.fsmonitor", "./watch.sh"]);
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::TrackedDifferenceObserved);
    assert_eq!(
        report
            .tracked
            .iter()
            .find(|r| r.path == "Folder/Note.md")
            .unwrap()
            .state,
        TrackedPathState::RawBytesDifferFromIndex
    );
    assert!(!p.join("SHOULD-NOT-EXIST").exists());
}

#[test]
fn special_index_flags_and_hardlinked_files_are_unknown() {
    let repo = fixture("sha1");
    let p = repo.path();
    git(p, &["update-index", "--skip-worktree", "Folder/Note.md"]);
    git(p, &["update-index", "--assume-unchanged", "Other.md"]);
    fs::remove_file(p.join("Folder/Note.md")).unwrap();
    fs::write(p.join("Other.md"), b"different\n").unwrap();
    fs::write(p.join("Intent.md"), b"untracked content\n").unwrap();
    git(p, &["add", "-N", "Intent.md"]);
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.status, CheckoutStatus::Unknown);
    assert_eq!(report.tracked.len(), 3);
    assert!(
        report
            .tracked
            .iter()
            .all(|r| r.state == TrackedPathState::Unknown)
    );

    let repo = fixture("sha1");
    let p = repo.path();
    let external = tempdir().unwrap();
    let outside = external.path().join("body");
    fs::write(&outside, b"other\n").unwrap();
    fs::remove_file(p.join("Other.md")).unwrap();
    fs::hard_link(&outside, p.join("Other.md")).unwrap();
    let report = inspect_checkout(p, ObjectFormat::Sha1).unwrap();
    assert_eq!(report.tracked[1].state, TrackedPathState::Unknown);
    assert_eq!(fs::read(&outside).unwrap(), b"other\n");
}
