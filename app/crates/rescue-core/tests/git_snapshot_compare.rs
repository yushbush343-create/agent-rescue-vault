use rescue_core::{
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_branch_fetch, prepare_shallow_branch_fetch,
        verify_fetch_envelope,
    },
    git_note_review::GitNoteOrigin,
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_remote::RemoteRefs,
    git_snapshot_compare::{GitNoteChangeKind, MAX_COMPARISON_PATHS, compare_git_snapshots},
    git_tree::MAX_TREE_ENTRIES,
};

const BEFORE_AD: &[u8] = include_bytes!("fixtures/upload-pack/compare-before-ad.bin");
const BEFORE_RESPONSE: &[u8] = include_bytes!("fixtures/upload-pack/compare-before-response.bin");
const AFTER_AD: &[u8] = include_bytes!("fixtures/upload-pack/compare-after-ad.bin");
const AFTER_RESPONSE: &[u8] = include_bytes!("fixtures/upload-pack/compare-after-response.bin");
const OWNER: &str = "fixture-owner";
const REPO: &str = "fixture-repo";
const BRANCH: &str = "main";

fn decode_fixture(ad: &[u8], response: &[u8]) -> DecodedPack {
    let request = prepare_shallow_branch_fetch(ad, BRANCH).unwrap();
    decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, response).unwrap(),
    )
    .unwrap()
}

fn snapshot(before: bool, owner: &str, repo: &str, branch: &str) -> VerifiedPublicGitSnapshot {
    let (ad, response, oid) = if before {
        (
            BEFORE_AD,
            BEFORE_RESPONSE,
            include_str!("fixtures/upload-pack/compare-before-oid.txt").trim(),
        )
    } else {
        (
            AFTER_AD,
            AFTER_RESPONSE,
            include_str!("fixtures/upload-pack/compare-after-oid.txt").trim(),
        )
    };
    VerifiedPublicGitSnapshot::from_local_snapshot(
        decode_fixture(ad, response),
        owner,
        repo,
        branch,
        oid,
    )
    .unwrap()
}

#[test]
fn real_git_snapshots_report_exact_changes_and_do_not_infer_skipped_deletion() {
    use GitNoteChangeKind::*;
    let before = snapshot(true, OWNER, REPO, BRANCH);
    let after = snapshot(false, OWNER, REPO, BRANCH);
    let report = compare_git_snapshots(
        &before,
        &after,
        before.source().commit_id(),
        after.source().commit_id(),
    )
    .unwrap();
    assert_eq!(report.origin(), GitNoteOrigin::LocalSnapshot);
    assert_eq!(report.owner(), OWNER);
    assert_eq!(report.repo(), REPO);
    assert_eq!(report.branch(), BRANCH);
    assert_eq!(report.before_commit(), before.source().commit_id());
    assert_eq!(report.after_commit(), after.source().commit_id());
    assert_eq!(report.before_skipped_count(), 2);
    assert_eq!(report.after_skipped_count(), 2);
    let rows: Vec<_> = report
        .changes()
        .iter()
        .map(|r| (r.path(), r.kind()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("Added.md", Added),
            ("Deleted.md", Deleted),
            ("Eligible.md", BecameEligible),
            ("Folder.md", BecameIneligible),
            ("Ineligible.md", BecameIneligible),
            ("Modified.md", Modified),
            ("Unchanged.md", Unchanged),
        ]
    );
    let changed = &report.changes()[5];
    assert_eq!(
        changed.before_blob_id(),
        Some("f6238cacde9151e1ce504de0b739798020842b98")
    );
    assert_eq!(
        changed.after_blob_id(),
        Some("c64b087e1da2ddf6e48b12817c98940b86f94a65")
    );
    assert_eq!(report.changes()[2].before_blob_id(), None); // never disclose skipped object
    assert_eq!(report.changes()[3].after_blob_id(), None); // directory at same path
    assert_eq!(report.changes()[4].after_blob_id(), None); // unreadable body
    assert_eq!(
        report.changes()[6].before_blob_id(),
        report.changes()[6].after_blob_id()
    );
    for kind in [Added, Modified, Deleted, Unchanged, BecameEligible] {
        assert_eq!(report.count(kind), 1);
    }
    assert_eq!(report.count(BecameIneligible), 2);
    let reverse = compare_git_snapshots(
        &after,
        &before,
        after.source().commit_id(),
        before.source().commit_id(),
    )
    .unwrap();
    assert_eq!(reverse.count(BecameEligible), 2);
    assert_eq!(reverse.count(BecameIneligible), 1);
    assert_eq!(reverse.changes()[3].kind(), BecameEligible);
    assert_eq!(reverse.changes()[3].before_blob_id(), None);
}

#[test]
fn exact_repo_branch_identity_and_reviewed_tips_required() {
    let before = snapshot(true, OWNER, REPO, BRANCH);
    let after = snapshot(false, OWNER, REPO, BRANCH);
    for changed in [
        snapshot(false, "different-owner", REPO, BRANCH),
        snapshot(false, OWNER, "different-repo", BRANCH),
        snapshot(false, OWNER, REPO, "other-branch"),
        snapshot(false, OWNER, "Fixture-repo", BRANCH),
    ] {
        assert!(
            compare_git_snapshots(
                &before,
                &changed,
                before.source().commit_id(),
                changed.source().commit_id()
            )
            .is_err()
        );
    }
    assert!(
        compare_git_snapshots(
            &before,
            &after,
            after.source().commit_id(),
            after.source().commit_id()
        )
        .is_err()
    );
    assert!(
        compare_git_snapshots(
            &before,
            &after,
            before.source().commit_id(),
            before.source().commit_id()
        )
        .is_err()
    );
    let same = compare_git_snapshots(
        &before,
        &before,
        before.source().commit_id(),
        before.source().commit_id(),
    )
    .unwrap();
    assert_eq!(same.changes().len(), before.snapshot().markdown().len());
    assert!(
        same.changes()
            .iter()
            .all(|row| row.kind() == GitNoteChangeKind::Unchanged)
    );
}

fn git_snapshot_at_entry_count(
    dir: &std::path::Path,
    prefix: &str,
    count: usize,
) -> std::io::Result<VerifiedPublicGitSnapshot> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let git = |args: &[&str], input: &[u8]| -> Vec<u8> {
        let mut child = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{args:?}");
        output.stdout
    };
    let blob = git(&["hash-object", "-w", "--stdin"], b"note\n");
    let blob = std::str::from_utf8(&blob).unwrap().trim();
    let entries: String = (0..count)
        .map(|n| format!("100644 blob {blob}\t{prefix}{n:04}.md\n"))
        .collect();
    let tree = git(&["mktree"], entries.as_bytes());
    let tree = std::str::from_utf8(&tree).unwrap().trim();
    let commit = git(&["commit-tree", tree, "-m", "bounded fixture"], b"");
    let commit = std::str::from_utf8(&commit).unwrap().trim();
    let pack = git(
        &["pack-objects", "--stdout", "--revs", "--window=0"],
        format!("{commit}\n").as_bytes(),
    );
    let mut response = b"0008NAK\n".to_vec();
    response.extend(pack);
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [(BRANCH.into(), commit.into())].into(),
    };
    let request = prepare_branch_fetch(&refs, BRANCH)?;
    let decoded = decode_fetch_pack(&request, &verify_fetch_envelope(&request, &response)?)?;
    VerifiedPublicGitSnapshot::from_local_snapshot(decoded, OWNER, REPO, BRANCH, commit)
}

#[test]
fn real_git_entry_limit_union_is_bounded_and_ordered() {
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new("git")
        .current_dir(dir.path())
        .args(["init", "-q", "--object-format=sha1", "-b", "main"])
        .status()
        .unwrap();
    assert!(status.success());
    let before = git_snapshot_at_entry_count(dir.path(), "a", MAX_TREE_ENTRIES).unwrap();
    let after = git_snapshot_at_entry_count(dir.path(), "b", MAX_TREE_ENTRIES).unwrap();
    let report = compare_git_snapshots(
        &before,
        &after,
        before.source().commit_id(),
        after.source().commit_id(),
    )
    .unwrap();
    assert_eq!(report.changes().len(), MAX_COMPARISON_PATHS);
    assert_eq!(report.count(GitNoteChangeKind::Deleted), MAX_TREE_ENTRIES);
    assert_eq!(report.count(GitNoteChangeKind::Added), MAX_TREE_ENTRIES);
    assert!(
        report
            .changes()
            .windows(2)
            .all(|pair| pair[0].path() < pair[1].path())
    );
    assert!(git_snapshot_at_entry_count(dir.path(), "c", MAX_TREE_ENTRIES + 1).is_err());
}
