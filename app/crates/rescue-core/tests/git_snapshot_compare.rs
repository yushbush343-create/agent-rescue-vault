use rescue_core::{
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_branch_fetch, prepare_shallow_branch_fetch,
        verify_fetch_envelope,
    },
    git_note_review::GitNoteOrigin,
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_remote::RemoteRefs,
    git_snapshot_compare::{
        GitNoteChangeKind, GitSnapshotComparisonSummary, MAX_COMPARISON_PATHS,
        compare_git_snapshots,
    },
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
    assert_eq!(
        report.summary(),
        GitSnapshotComparisonSummary {
            added: 1,
            modified: 1,
            deleted: 1,
            unchanged: 1,
            became_eligible: 1,
            became_ineligible: 2,
            before_skipped: 2,
            after_skipped: 2,
            total: 7,
        }
    );
    assert_summary_consistent(&report, &before, &after);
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
    assert_summary_consistent(&reverse, &after, &before);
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
    let git = |args: &[&str], input: &[u8]| git_fixture(dir, args, input);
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
    assert_summary_consistent(&report, &before, &after);
    assert!(
        report
            .changes()
            .windows(2)
            .all(|pair| pair[0].path() < pair[1].path())
    );
    assert!(git_snapshot_at_entry_count(dir.path(), "c", MAX_TREE_ENTRIES + 1).is_err());
}

fn assert_summary_consistent(
    report: &rescue_core::git_snapshot_compare::GitSnapshotComparison,
    before: &VerifiedPublicGitSnapshot,
    after: &VerifiedPublicGitSnapshot,
) {
    use GitNoteChangeKind::*;
    let summary = report.summary();
    assert_eq!(summary.total, report.changes().len());
    assert_eq!(summary.added, report.count(Added));
    assert_eq!(summary.modified, report.count(Modified));
    assert_eq!(summary.deleted, report.count(Deleted));
    assert_eq!(summary.unchanged, report.count(Unchanged));
    assert_eq!(summary.became_eligible, report.count(BecameEligible));
    assert_eq!(summary.became_ineligible, report.count(BecameIneligible));
    assert_eq!(
        summary.before_skipped,
        before.snapshot().skipped_markdown_count()
    );
    assert_eq!(
        summary.after_skipped,
        after.snapshot().skipped_markdown_count()
    );
    assert_eq!(
        summary.added
            + summary.modified
            + summary.deleted
            + summary.unchanged
            + summary.became_eligible
            + summary.became_ineligible,
        summary.total,
    );
    assert_eq!(
        summary.deleted + summary.modified + summary.unchanged + summary.became_ineligible,
        before.snapshot().markdown().len(),
    );
    assert_eq!(
        summary.added + summary.modified + summary.unchanged + summary.became_eligible,
        after.snapshot().markdown().len(),
    );
}

fn git_fixture(dir: &std::path::Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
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

fn real_commit(
    dir: &std::path::Path,
    entries: &[(&str, &[u8])],
    parent: Option<&str>,
) -> (String, String, Vec<String>) {
    let mut lines = String::new();
    let mut blobs = Vec::new();
    for (path, content) in entries {
        let blob = String::from_utf8(git_fixture(dir, &["hash-object", "-w", "--stdin"], content))
            .unwrap();
        let blob = blob.trim().to_owned();
        lines.push_str(&format!("100644 blob {blob}\t{path}\n"));
        blobs.push(blob);
    }
    let tree = String::from_utf8(git_fixture(dir, &["mktree"], lines.as_bytes()))
        .unwrap()
        .trim()
        .to_owned();
    let mut args = vec!["commit-tree", &tree, "-m", "fixture"];
    if let Some(parent) = parent {
        args.extend(["-p", parent]);
    }
    let commit = String::from_utf8(git_fixture(dir, &args, b""))
        .unwrap()
        .trim()
        .to_owned();
    (commit, tree, blobs)
}

fn real_shallow_response(dir: &std::path::Path, tip: &str) -> (Vec<u8>, Vec<u8>) {
    git_fixture(dir, &["update-ref", "refs/heads/main", tip], b"");
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git_fixture(
        dir,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    ));
    let request = prepare_shallow_branch_fetch(&ad, BRANCH).unwrap();
    let response = git_fixture(
        dir,
        &["upload-pack", "--stateless-rpc", "."],
        request.as_bytes(),
    );
    (ad, response)
}

fn local_snapshot(
    ad: &[u8],
    response: &[u8],
    tip: &str,
) -> std::io::Result<VerifiedPublicGitSnapshot> {
    VerifiedPublicGitSnapshot::from_local_snapshot(
        decode_fixture(ad, response),
        OWNER,
        REPO,
        BRANCH,
        tip,
    )
}

#[test]
fn genuine_case_sensitive_transition_is_not_rename_inference_and_collision_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git_fixture(
        repo,
        &["init", "-q", "--object-format=sha1", "-b", BRANCH],
        b"",
    );
    let (old, _, _) = real_commit(repo, &[("Note.md", b"same"), ("Upper.md", b"old")], None);
    let (old_ad, old_response) = real_shallow_response(repo, &old);
    let before = local_snapshot(&old_ad, &old_response, &old).unwrap();
    let (new, _, _) = real_commit(
        repo,
        &[("note.md", b"same"), ("Upper.MD", b"old")],
        Some(&old),
    );
    let (new_ad, new_response) = real_shallow_response(repo, &new);
    let after = local_snapshot(&new_ad, &new_response, &new).unwrap();
    let report = compare_git_snapshots(&before, &after, &old, &new).unwrap();
    let rows: Vec<_> = report
        .changes()
        .iter()
        .map(|r| (r.path(), r.kind()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("Note.md", GitNoteChangeKind::Deleted),
            ("Upper.md", GitNoteChangeKind::Deleted), // exact lowercase extension path absent
            ("note.md", GitNoteChangeKind::Added),
        ]
    );
    assert_eq!(
        report.changes()[0].before_blob_id(),
        report.changes()[2].after_blob_id()
    );
    assert_summary_consistent(&report, &before, &after);

    // Git itself permits case-colliding names; our selected graph validator
    // rejects the whole snapshot rather than returning a partial diff.
    let (collision, _, _) = real_commit(repo, &[("Note.md", b"a"), ("note.md", b"b")], Some(&new));
    let (ad, response) = real_shallow_response(repo, &collision);
    assert!(local_snapshot(&ad, &response, &collision).is_err());
}

#[test]
fn genuine_extra_historical_objects_cannot_change_selected_comparison() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git_fixture(
        repo,
        &["init", "-q", "--object-format=sha1", "-b", BRANCH],
        b"",
    );
    let (old, old_tree, old_blobs) = real_commit(
        repo,
        &[
            ("Note.md", b"historical note"),
            ("Deleted.md", b"old private"),
        ],
        None,
    );
    let (old_ad, old_response) = real_shallow_response(repo, &old);
    let before = local_snapshot(&old_ad, &old_response, &old).unwrap();
    let (tip, new_tree, new_blobs) = real_commit(
        repo,
        &[("Note.md", b"current note"), ("Added.md", b"new note")],
        Some(&old),
    );
    let (ad, response) = real_shallow_response(repo, &tip);
    let clean = local_snapshot(&ad, &response, &tip).unwrap();

    // A hostile but correctly checksummed pack can carry noncommit objects
    // from the old snapshot. It must never change the explicitly selected tree
    // or add old blob IDs to the new side of the comparison.
    let mut ids = vec![tip.clone(), new_tree];
    ids.extend(new_blobs);
    ids.push(old_tree);
    ids.extend(old_blobs.clone());
    let mut response = format!("0034shallow {tip}00000008NAK\n").into_bytes();
    response.extend(git_fixture(
        repo,
        &["pack-objects", "--stdout", "--window=0"],
        format!("{}\n", ids.join("\n")).as_bytes(),
    ));
    let decoded = decode_fixture(&ad, &response);
    assert!(decoded.get(&old_blobs[0]).is_some());
    let hostile =
        VerifiedPublicGitSnapshot::from_local_snapshot(decoded, OWNER, REPO, BRANCH, &tip).unwrap();
    let a = compare_git_snapshots(&before, &clean, &old, &tip).unwrap();
    let b = compare_git_snapshots(&before, &hostile, &old, &tip).unwrap();
    assert_eq!(a.summary(), b.summary());
    for (a, b) in a.changes().iter().zip(b.changes()) {
        assert_eq!(
            (a.path(), a.kind(), a.before_blob_id(), a.after_blob_id()),
            (b.path(), b.kind(), b.before_blob_id(), b.after_blob_id())
        );
        assert!(
            !old_blobs
                .iter()
                .any(|id| b.after_blob_id() == Some(id.as_str()))
        );
    }
    assert_summary_consistent(&b, &before, &hostile);
}
