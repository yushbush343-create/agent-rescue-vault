#![cfg(any(target_os = "linux", target_os = "android"))]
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
fn exact_selected_nested_utf8_notes_materialize_as_new_private_subset_only() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, snap) = fixture(root.path());
    let original_index = fs::read(repo.join(".git/index")).unwrap();
    let selections = [
        selected(&snap, "Docs/Umñ.md"),
        selected(&snap, "Docs/Note.md"),
    ];
    let plan =
        prepare_private_checkout(&snap, snap.source().commit_id(), "copy-1", &selections).unwrap();
    assert_eq!(plan.manifest().entries().len(), 2);
    assert_eq!(plan.manifest().entries()[0].path(), "Docs/Note.md");
    assert_eq!(plan.manifest().entries()[1].path(), "Docs/Umñ.md");
    let digest = plan.digest().to_owned();
    let reverse = prepare_private_checkout(
        &snap,
        snap.source().commit_id(),
        "copy-1",
        &[selections[1], selections[0]],
    )
    .unwrap();
    assert_eq!(reverse.digest(), digest);
    assert!(!parent.join("copy-1").exists());
    let approved = plan.confirm(&digest).unwrap();
    let result = approved.materialize(&parent).unwrap();
    assert!(result.durability_confirmed());
    let output = parent.join("copy-1");
    assert_eq!(
        fs::read(output.join("Docs/Note.md")).unwrap(),
        b"exact nested note\r\n"
    );
    assert_eq!(
        fs::read(output.join("Docs/Umñ.md")).unwrap(),
        b"UTF-8 private note\n"
    );
    for path in [".git", ".hidden", "Other.md", "config.txt"] {
        assert!(!output.join(path).exists());
    }
    let manifest = fs::read_to_string(output.join(".agent-rescue-checkout.json")).unwrap();
    assert!(manifest.contains(snap.source().commit_id()));
    assert!(manifest.contains("Docs/Note.md"));
    assert!(!manifest.contains("exact nested note"));
    assert!(!manifest.contains("UTF-8 private note"));
    assert_eq!(
        fs::metadata(&output).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(output.join("Docs/Note.md"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), original_index);
    assert_eq!(
        value(&repo, &["rev-parse", "HEAD"]),
        snap.source().commit_id()
    );
}

#[test]
fn rejects_stale_wrong_blob_hidden_traversal_duplicate_and_bad_digest() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (_, snap) = fixture(root.path());
    let entry = selected(&snap, "Docs/Note.md");
    let tip = snap.source().commit_id();
    let wrong = "1111111111111111111111111111111111111111";
    assert!(prepare_private_checkout(&snap, wrong, "copy", &[entry]).is_err());
    assert!(prepare_private_checkout(&snap, tip, "../copy", &[entry]).is_err());
    assert!(prepare_private_checkout(&snap, tip, "copy", &[entry, entry]).is_err());
    for path in [
        "../Note.md",
        ".hidden/Hidden.md",
        "Docs/note.md",
        ".agent-rescue-checkout.json",
    ] {
        assert!(
            prepare_private_checkout(
                &snap,
                tip,
                "copy",
                &[CheckoutSelection {
                    path,
                    blob_id: entry.blob_id
                }]
            )
            .is_err()
        );
    }
    assert!(
        prepare_private_checkout(
            &snap,
            tip,
            "copy",
            &[CheckoutSelection {
                path: entry.path,
                blob_id: wrong
            }]
        )
        .is_err()
    );
    let plan = prepare_private_checkout(&snap, tip, "copy", &[entry]).unwrap();
    assert!(plan.confirm("wrong").is_err());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
}

#[test]
fn existing_destination_or_symlink_is_never_overwritten_or_left_with_stage_files() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (_, snap) = fixture(root.path());
    let selected = [selected(&snap, "Docs/Note.md")];
    fs::create_dir(parent.join("exists")).unwrap();
    fs::write(parent.join("exists/keep"), b"sentinel").unwrap();
    std::os::unix::fs::symlink(parent.join("exists"), parent.join("link")).unwrap();
    for id in ["exists", "link"] {
        let plan =
            prepare_private_checkout(&snap, snap.source().commit_id(), id, &selected).unwrap();
        let digest = plan.digest().to_owned();
        assert!(plan.confirm(&digest).unwrap().materialize(&parent).is_err());
    }
    assert_eq!(fs::read(parent.join("exists/keep")).unwrap(), b"sentinel");
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 2);
    let shared = root.path().join("shared");
    fs::create_dir(&shared).unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
    let plan =
        prepare_private_checkout(&snap, snap.source().commit_id(), "copy", &selected).unwrap();
    let digest = plan.digest().to_owned();
    assert!(plan.confirm(&digest).unwrap().materialize(&shared).is_err());
    assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
}

#[test]
fn concurrent_same_destination_is_atomic_noclobber_and_parent_alias_is_refused() {
    use std::sync::{Arc, Barrier};
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (_, snap) = fixture(root.path());
    let selections = [selected(&snap, "Docs/Note.md")];
    let alias = root.path().join("alias");
    std::os::unix::fs::symlink(&parent, &alias).unwrap();
    let plan =
        prepare_private_checkout(&snap, snap.source().commit_id(), "alias-copy", &selections)
            .unwrap();
    let digest = plan.digest().to_owned();
    let trailing_alias = PathBuf::from(format!("{}/", alias.display()));
    assert!(
        plan.confirm(&digest)
            .unwrap()
            .materialize(&trailing_alias)
            .is_err()
    );
    assert!(!parent.join("alias-copy").exists());

    let plan1 =
        prepare_private_checkout(&snap, snap.source().commit_id(), "race", &selections).unwrap();
    let plan2 =
        prepare_private_checkout(&snap, snap.source().commit_id(), "race", &selections).unwrap();
    let digest1 = plan1.digest().to_owned();
    let digest2 = plan2.digest().to_owned();
    let approved1 = plan1.confirm(&digest1).unwrap();
    let approved2 = plan2.confirm(&digest2).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let first_barrier = barrier.clone();
    let first_parent = parent.clone();
    let first = std::thread::spawn(move || {
        first_barrier.wait();
        approved1.materialize(&first_parent)
    });
    let second_parent = parent.clone();
    let second = std::thread::spawn(move || {
        barrier.wait();
        approved2.materialize(&second_parent)
    });
    let outcomes = [first.join().unwrap(), second.join().unwrap()];
    assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        fs::read(parent.join("race/Docs/Note.md")).unwrap(),
        b"exact nested note\r\n"
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
}

#[test]
fn readback_binds_reviewed_plan_manifest_bytes_and_exact_observed_private_subset() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, snap) = fixture(root.path());
    let selections = [
        selected(&snap, "Docs/Note.md"),
        selected(&snap, "Docs/Umñ.md"),
    ];
    let make = || {
        prepare_private_checkout(&snap, snap.source().commit_id(), "checked", &selections).unwrap()
    };
    let plan = make();
    let digest = plan.digest().to_owned();
    assert!(plan.verify_published(&parent, &digest).is_err()); // no directory
    plan.confirm(&digest).unwrap().materialize(&parent).unwrap();
    let expected = make();
    let output = parent.join("checked");
    let manifest = output.join(".agent-rescue-checkout.json");
    let manifest_before = fs::read(&manifest).unwrap();
    let index_before = fs::read(repo.join(".git/index")).unwrap();
    let report = expected.verify_published(&parent, &digest).unwrap();
    assert_eq!(report.verified_notes(), 2);
    assert_eq!(
        report.verified_bytes(),
        b"exact nested note\r\n".len() + "UTF-8 private note\n".len()
    );
    assert_eq!(report.verified_directories(), 2);
    assert_eq!(fs::read(&manifest).unwrap(), manifest_before);
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index_before);
    assert!(expected.verify_published(&parent, &"0".repeat(64)).is_err());

    let mut reformatted = manifest_before.clone();
    reformatted.push(b'\n');
    fs::write(&manifest, &reformatted).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err()); // exact manifest bytes
    assert_eq!(fs::read(&manifest).unwrap(), reformatted);
    fs::write(&manifest, &manifest_before).unwrap();
    let note = output.join("Docs/Note.md");
    fs::write(&note, b"edited nested note\r\n").unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
    assert_eq!(fs::read(&note).unwrap(), b"edited nested note\r\n");
    fs::write(&note, b"exact nested note\r\n").unwrap();
    fs::write(output.join("Docs/New.md"), b"unreviewed note").unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
    assert_eq!(
        fs::read(output.join("Docs/New.md")).unwrap(),
        b"unreviewed note"
    );
    fs::remove_file(output.join("Docs/New.md")).unwrap();
    fs::create_dir(output.join("unexpected-dir")).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
    fs::remove_dir(output.join("unexpected-dir")).unwrap();
    fs::remove_file(&note).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
    assert!(!note.exists());
}

#[test]
fn readback_rejects_aliases_nonregular_and_hardlinked_files_without_following() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (_, snap) = fixture(root.path());
    let selections = [selected(&snap, "Docs/Note.md")];
    let make = || {
        prepare_private_checkout(&snap, snap.source().commit_id(), "checked", &selections).unwrap()
    };
    let plan = make();
    let digest = plan.digest().to_owned();
    plan.confirm(&digest).unwrap().materialize(&parent).unwrap();
    let expected = make();
    let output = parent.join("checked");
    let note = output.join("Docs/Note.md");
    let alias = root.path().join("parent-alias");
    std::os::unix::fs::symlink(&parent, &alias).unwrap();
    assert!(expected.verify_published(&alias, &digest).is_err());
    let outside = root.path().join("outside");
    fs::write(&outside, b"exact nested note\r\n").unwrap();
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o600)).unwrap();
    fs::remove_file(&note).unwrap();
    std::os::unix::fs::symlink(&outside, &note).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
    fs::remove_file(&note).unwrap();
    fs::hard_link(&outside, &note).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
    fs::remove_file(&note).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&note)
            .status()
            .unwrap()
            .success()
    );
    assert!(expected.verify_published(&parent, &digest).is_err());
    assert_eq!(fs::read(&outside).unwrap(), b"exact nested note\r\n");
    fs::remove_file(&note).unwrap();
    fs::write(&note, b"exact nested note\r\n").unwrap();
    fs::set_permissions(&note, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err()); // private mode changed
    fs::set_permissions(&note, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_ok());
    fs::rename(output.join("Docs"), output.join("Moved")).unwrap();
    std::os::unix::fs::symlink(output.join("Moved"), output.join("Docs")).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_err());
}

#[test]
fn real_git_subset_readback_rejects_continuously_unexpected_namespace_during_churn() {
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    };
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (_, snap) = fixture(root.path());
    let selection = [selected(&snap, "Docs/Note.md")];
    let make =
        || prepare_private_checkout(&snap, snap.source().commit_id(), "churn", &selection).unwrap();
    let plan = make();
    let digest = plan.digest().to_owned();
    plan.confirm(&digest).unwrap().materialize(&parent).unwrap();
    let expected = make();
    let docs = parent.join("churn/Docs");
    let first = docs.join("Unexpected-a.md");
    let second = docs.join("Unexpected-b.md");
    // At least one extra path exists for the entire concurrent interval.
    // Writer creates the next before deleting the previous, so there is
    // never an intentionally valid subset between changes.
    fs::write(&first, b"not selected a").unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let barrier = Arc::new(Barrier::new(2));
    let worker_barrier = barrier.clone();
    let a = first.clone();
    let b = second.clone();
    let writer = std::thread::spawn(move || {
        worker_barrier.wait();
        while !worker_stop.load(Ordering::Acquire) {
            fs::write(&b, b"not selected b").unwrap();
            fs::remove_file(&a).unwrap();
            fs::write(&a, b"not selected a").unwrap();
            fs::remove_file(&b).unwrap();
        }
    });
    barrier.wait();
    let rejected = (0..24).all(|_| expected.verify_published(&parent, &digest).is_err());
    stop.store(true, Ordering::Release);
    writer.join().unwrap();
    assert!(
        rejected,
        "readback must not claim a continuously unexpected namespace"
    );
    assert_eq!(
        fs::read(docs.join("Note.md")).unwrap(),
        b"exact nested note\r\n"
    );
    assert_eq!(fs::read(&first).unwrap(), b"not selected a");
    assert!(!second.exists());
    // The test owner removes the unreviewed fixture file; readback never did.
    fs::remove_file(first).unwrap();
    assert!(expected.verify_published(&parent, &digest).is_ok());
}

#[test]
fn native_checkout_review_reads_exact_immutable_selected_body_in_manifest_order() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, snap) = fixture(root.path());
    let selection = [
        selected(&snap, "Docs/Umñ.md"),
        selected(&snap, "Docs/Note.md"),
    ];
    let plan =
        prepare_private_checkout(&snap, snap.source().commit_id(), "review-only", &selection)
            .unwrap();
    let digest_before = plan.digest().to_owned();
    assert_eq!(plan.manifest().owner(), "fixture-owner");
    assert_eq!(plan.manifest().repo(), "fixture-repo");
    assert_eq!(plan.manifest().branch(), "main");
    assert_eq!(plan.manifest().entries()[0].path(), "Docs/Note.md");
    assert_eq!(plan.manifest().entries()[1].path(), "Docs/Umñ.md");
    assert_eq!(
        plan.review_note_body(0).unwrap().as_bytes(),
        b"exact nested note\r\n"
    );
    assert_eq!(plan.review_note_body(1).unwrap(), "UTF-8 private note\n");
    assert!(plan.review_note_body(2).is_none());
    assert!(plan.review_note_body(usize::MAX).is_none());
    let index_before = fs::read(repo.join(".git/index")).unwrap();
    // The reviewed plan must never read the live source checkout. Even after
    // it changes, the exact original decoded snapshot remains the review.
    fs::write(repo.join("Docs/Note.md"), b"changed live source only").unwrap();
    assert_eq!(
        plan.review_note_body(0).unwrap().as_bytes(),
        b"exact nested note\r\n"
    );
    assert_eq!(plan.digest(), digest_before);
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index_before);
    assert!(plan.confirm("not-approved").is_err());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
}

#[test]
fn native_review_preserves_unicode_bom_combining_marks_tabs_and_no_final_newline() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, _) = fixture(root.path());
    let exact = "\u{feff}Cafe\u{301} 🧪\tline\r\nlast";
    fs::write(repo.join("Docs/Note.md"), exact.as_bytes()).unwrap();
    git(&repo, &["add", "Docs/Note.md"], b"");
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "unicode"],
        b"",
    );
    let snap = snapshot(&repo);
    let selection = [selected(&snap, "Docs/Note.md")];
    let plan = prepare_private_checkout(
        &snap,
        snap.source().commit_id(),
        "unicode-review",
        &selection,
    )
    .unwrap();
    assert_eq!(
        plan.review_note_body(0).unwrap().as_bytes(),
        exact.as_bytes()
    );
    assert_eq!(plan.manifest().entries()[0].byte_count(), exact.len());
    assert!(!plan.review_note_body(0).unwrap().ends_with('\n'));
    assert!(!parent.join("unicode-review").exists());
}

#[test]
fn approved_publish_and_readback_retains_exact_multinote_plan_and_does_not_overwrite() {
    use rescue_core::git_checkout_rehearsal::CheckoutPublicationReadback;
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (repo, snap) = fixture(root.path());
    let selected = [
        selected(&snap, "Docs/Note.md"),
        selected(&snap, "Docs/Umñ.md"),
    ];
    let prepare = || {
        prepare_private_checkout(&snap, snap.source().commit_id(), "verified-copy", &selected)
            .unwrap()
    };
    let index_before = fs::read(repo.join(".git/index")).unwrap();
    let plan = prepare();
    let digest = plan.digest().to_owned();
    let published = plan
        .confirm(&digest)
        .unwrap()
        .materialize_and_verify(&parent)
        .unwrap();
    assert!(published.durability_confirmed());
    let CheckoutPublicationReadback::Verified(report) = published.readback() else {
        panic!("expected exact readback of published subset");
    };
    assert_eq!(report.verified_notes(), 2);
    assert_eq!(
        report.verified_bytes(),
        b"exact nested note\r\n".len() + "UTF-8 private note\n".len()
    );
    assert_eq!(report.verified_directories(), 2);
    assert_eq!(published.manifest().destination_id(), "verified-copy");
    assert_eq!(published.review_digest(), digest);
    let output = parent.join("verified-copy");
    let manifest_before = fs::read(output.join(".agent-rescue-checkout.json")).unwrap();
    assert_eq!(
        fs::read(output.join("Docs/Note.md")).unwrap(),
        b"exact nested note\r\n"
    );
    assert_eq!(
        fs::read(output.join("Docs/Umñ.md")).unwrap(),
        b"UTF-8 private note\n"
    );
    assert!(
        prepare()
            .confirm(&digest)
            .unwrap()
            .materialize_and_verify(&parent)
            .is_err()
    );
    assert_eq!(
        fs::read(output.join(".agent-rescue-checkout.json")).unwrap(),
        manifest_before
    );
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index_before);
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
}

#[test]
fn deceptive_existing_subset_or_symlink_does_not_become_publication_success() {
    let root = tempdir().unwrap();
    let parent = private_parent(root.path());
    let (_, snap) = fixture(root.path());
    let selected = [selected(&snap, "Docs/Note.md")];
    let prepare =
        |dest| prepare_private_checkout(&snap, snap.source().commit_id(), dest, &selected).unwrap();
    let old = prepare("exists");
    let digest = old.digest().to_owned();
    old.confirm(&digest).unwrap().materialize(&parent).unwrap();
    // Exact contents already existing are NOT proof this invocation published.
    assert!(
        prepare("exists")
            .confirm(&digest)
            .unwrap()
            .materialize_and_verify(&parent)
            .is_err()
    );
    std::os::unix::fs::symlink(parent.join("exists"), parent.join("alias")).unwrap();
    let alias = prepare("alias");
    let digest = alias.digest().to_owned();
    assert!(
        alias
            .confirm(&digest)
            .unwrap()
            .materialize_and_verify(&parent)
            .is_err()
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 2);
}

#[test]
fn app_private_root_authority_materializes_exact_subset_and_refuses_replaced_parent() {
    use rescue_core::{
        checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot},
        git_checkout_rehearsal::CheckoutPublicationReadback,
    };
    let temp = tempdir().unwrap();
    let app = private_parent(temp.path());
    let (_, snap) = fixture(temp.path());
    let root = PrivateCheckoutRoot::prepare(&app).unwrap();
    let selected = [
        selected(&snap, "Docs/Note.md"),
        selected(&snap, "Docs/Umñ.md"),
    ];
    let plan =
        |dest| prepare_private_checkout(&snap, snap.source().commit_id(), dest, &selected).unwrap();
    let good = plan("exact");
    let digest = good.digest().to_owned();
    let result = good
        .confirm(&digest)
        .unwrap()
        .materialize_in_private_root(&root)
        .unwrap();
    let CheckoutPublicationReadback::Verified(report) = result.readback() else {
        panic!("unverified exact subset")
    };
    assert_eq!(report.verified_notes(), 2);
    assert_eq!(result.review_digest(), digest);
    let parent = app.join(PRIVATE_CHECKOUT_DIRECTORY);
    assert_eq!(
        fs::read(parent.join("exact/Docs/Note.md")).unwrap(),
        b"exact nested note\r\n"
    );
    assert_eq!(
        fs::read(parent.join("exact/Docs/Umñ.md")).unwrap(),
        b"UTF-8 private note\n"
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    assert!(
        plan("exact")
            .confirm(&digest)
            .unwrap()
            .materialize_in_private_root(&root)
            .is_err()
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    let moved = app.join("moved-parent");
    fs::rename(&parent, &moved).unwrap();
    fs::create_dir(&parent).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    let bad = plan("other");
    let digest = bad.digest().to_owned();
    assert!(
        bad.confirm(&digest)
            .unwrap()
            .materialize_in_private_root(&root)
            .is_err()
    );
    assert!(!parent.join("other").exists());
    assert!(!moved.join("other").exists());
}

#[test]
fn replaced_app_root_and_credential_shaped_destination_are_refused() {
    use rescue_core::checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot};
    let temp = tempdir().unwrap();
    let app = private_parent(temp.path());
    let (_, snap) = fixture(temp.path());
    let root = PrivateCheckoutRoot::prepare(&app).unwrap();
    let selected = [selected(&snap, "Docs/Note.md")];
    assert!(
        prepare_private_checkout(&snap, snap.source().commit_id(), "ghp_fixture", &selected)
            .is_err()
    );
    let plan =
        prepare_private_checkout(&snap, snap.source().commit_id(), "new-copy", &selected).unwrap();
    let digest = plan.digest().to_owned();
    let moved = temp.path().join("moved-app");
    fs::rename(&app, &moved).unwrap();
    fs::create_dir(&app).unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(app.join(PRIVATE_CHECKOUT_DIRECTORY)).unwrap();
    fs::set_permissions(
        app.join(PRIVATE_CHECKOUT_DIRECTORY),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    assert!(
        plan.confirm(&digest)
            .unwrap()
            .materialize_in_private_root(&root)
            .is_err()
    );
    assert_eq!(
        fs::read_dir(app.join(PRIVATE_CHECKOUT_DIRECTORY))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        fs::read_dir(moved.join(PRIVATE_CHECKOUT_DIRECTORY))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn approved_native_subset_refuses_permission_drift_before_publication() {
    use rescue_core::checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot};
    let temp = tempdir().unwrap();
    let app = private_parent(temp.path());
    let (_, snap) = fixture(temp.path());
    let root = PrivateCheckoutRoot::prepare(&app).unwrap();
    let selection = [selected(&snap, "Docs/Note.md")];
    let plan = prepare_private_checkout(
        &snap,
        snap.source().commit_id(),
        "permission-test",
        &selection,
    )
    .unwrap();
    let digest = plan.digest().to_owned();
    let approved = plan.confirm(&digest).unwrap();
    let parent = app.join(PRIVATE_CHECKOUT_DIRECTORY);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(approved.materialize_in_private_root(&root).is_err());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    assert_eq!(
        fs::metadata(&parent).unwrap().permissions().mode() & 0o777,
        0o755
    );
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    // The test owner explicitly reviews and approves again; no retry occurred.
    let fresh = prepare_private_checkout(
        &snap,
        snap.source().commit_id(),
        "permission-test",
        &selection,
    )
    .unwrap();
    let digest = fresh.digest().to_owned();
    assert!(
        fresh
            .confirm(&digest)
            .unwrap()
            .materialize_in_private_root(&root)
            .is_ok()
    );
}
