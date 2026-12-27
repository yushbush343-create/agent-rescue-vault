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
fn typed_review_exact_consent_and_root_binding_precede_durable_uncertainty() {
    use rescue_core::git_checkout_journal::{
        CheckoutJournal, CheckoutPublication, CheckoutReadbackStatus, generate_destination_id,
    };
    let dir = tempdir().unwrap();
    let parent = private_parent(dir.path());
    let (_, snapshot) = fixture(dir.path());
    let journal = CheckoutJournal::new(&parent);
    let leaf = generate_destination_id().unwrap();
    let make_plan = || {
        prepare_private_checkout(
            &snapshot,
            snapshot.source().commit_id(),
            &leaf,
            &[selected(&snapshot, "Docs/Note.md")],
        )
        .unwrap()
    };
    let plan = make_plan();
    let digest = plan.digest().to_owned();
    let review = journal.prepare(plan).unwrap();
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    assert!(journal.begin(review, "incorrect digest").is_err());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    let review = journal.prepare(make_plan()).unwrap();
    let other = tempdir().unwrap();
    fs::set_permissions(other.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        CheckoutJournal::new(other.path())
            .begin(review, &digest)
            .is_err()
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    let review = journal.prepare(make_plan()).unwrap();
    let authorization = journal.begin(review, &digest).unwrap();
    assert_eq!(
        authorization.attempt().publication(),
        CheckoutPublication::Uncertain
    );
    assert_eq!(
        authorization.attempt().readback(),
        CheckoutReadbackStatus::NotObserved
    );
    assert_eq!(authorization.attempt().note_count(), 1);
    assert_eq!(
        authorization.attempt().byte_count(),
        b"exact nested note\r\n".len()
    );
    drop(authorization); // simulated process loss before any worker call
    assert!(!parent.join(&leaf).exists());
    assert_eq!(
        CheckoutJournal::new(&parent).attempts().unwrap()[0].digest(),
        digest
    );
    assert!(
        journal
            .begin(journal.prepare(make_plan()).unwrap(), &digest)
            .is_err()
    );
    let bytes = fs::read_to_string(parent.join(".checkout-attempts.json")).unwrap();
    for private in [
        "fixture-owner",
        "fixture-repo",
        "Docs/Note.md",
        "exact nested note",
    ] {
        assert!(!bytes.contains(private));
    }
}

#[test]
fn fixed_private_root_facade_materializes_once_and_records_exact_readback() {
    use rescue_core::{
        checkout_private_root::PrivateCheckoutRoot,
        git_checkout_journal::{
            CheckoutJournal, CheckoutPublication, CheckoutReadbackStatus, execute_private_checkout,
            generate_destination_id,
        },
    };
    let dir = tempdir().unwrap();
    let trusted = private_parent(dir.path());
    let (_, snapshot) = fixture(dir.path());
    let root = PrivateCheckoutRoot::prepare(&trusted).unwrap();
    let path = root.verified_path().unwrap();
    let leaf = generate_destination_id().unwrap();
    let make_plan = || {
        prepare_private_checkout(
            &snapshot,
            snapshot.source().commit_id(),
            &leaf,
            &[selected(&snapshot, "Docs/Note.md")],
        )
        .unwrap()
    };
    let plan = make_plan();
    let digest = plan.digest().to_owned();
    assert!(execute_private_checkout(&root, make_plan(), "wrong").is_err());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    let result = execute_private_checkout(&root, plan, &digest).unwrap();
    assert_eq!(result.destination_id(), leaf);
    assert_eq!(result.digest(), digest);
    assert_eq!(
        result.publication(),
        CheckoutPublication::ReportedPublishedDurabilityConfirmed
    );
    assert_eq!(
        result.readback(),
        CheckoutReadbackStatus::ExactSubsetObserved
    );
    assert_eq!(
        fs::read(path.join(&leaf).join("Docs/Note.md")).unwrap(),
        b"exact nested note\r\n"
    );
    assert_eq!(
        CheckoutJournal::new(&path).attempts().unwrap(),
        vec![result]
    );
    assert!(execute_private_checkout(&root, make_plan(), &digest).is_err());
    assert_eq!(CheckoutJournal::new(&path).attempts().unwrap().len(), 1);
}

#[test]
fn fixed_private_root_replacement_or_corrupt_journal_never_materializes() {
    use rescue_core::{
        checkout_private_root::PrivateCheckoutRoot,
        git_checkout_journal::{execute_private_checkout, generate_destination_id},
    };
    let dir = tempdir().unwrap();
    let trusted = private_parent(dir.path());
    let (_, snapshot) = fixture(dir.path());
    let root = PrivateCheckoutRoot::prepare(&trusted).unwrap();
    let path = root.verified_path().unwrap();
    let leaf = generate_destination_id().unwrap();
    let make_plan = || {
        prepare_private_checkout(
            &snapshot,
            snapshot.source().commit_id(),
            &leaf,
            &[selected(&snapshot, "Docs/Note.md")],
        )
        .unwrap()
    };
    let digest = make_plan().digest().to_owned();
    fs::write(path.join(".checkout-attempts.json"), b"malformed").unwrap();
    assert!(execute_private_checkout(&root, make_plan(), &digest).is_err());
    assert!(!path.join(&leaf).exists());
    fs::rename(&path, path.with_extension("old")).unwrap();
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(execute_private_checkout(&root, make_plan(), &digest).is_err());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
}

#[test]
fn history_never_initializes_absent_parent_or_untouched_journal() {
    use rescue_core::{
        checkout_private_root::PrivateCheckoutRoot,
        git_checkout_journal::read_private_checkout_attempts,
    };
    let dir = tempdir().unwrap();
    let trusted = private_parent(dir.path());
    assert!(read_private_checkout_attempts(&trusted).unwrap().is_empty());
    assert_eq!(fs::read_dir(&trusted).unwrap().count(), 0);
    let root = PrivateCheckoutRoot::prepare(&trusted).unwrap();
    let path = root.verified_path().unwrap();
    assert!(read_private_checkout_attempts(&trusted).unwrap().is_empty());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    fs::write(path.join(".checkout-attempts.json"), b"malformed").unwrap();
    assert!(read_private_checkout_attempts(&trusted).is_err());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
    assert!(!path.join(".checkout-attempts.lock").exists());
}

#[test]
fn history_reopens_published_and_uncertain_without_touching_any_subset() {
    use rescue_core::{
        checkout_private_root::PrivateCheckoutRoot,
        git_checkout_journal::{
            CheckoutJournal, CheckoutPublication, CheckoutReadbackStatus, execute_private_checkout,
            generate_destination_id, read_private_checkout_attempts,
        },
    };
    let dir = tempdir().unwrap();
    let trusted = private_parent(dir.path());
    let (_, snapshot) = fixture(dir.path());
    let root = PrivateCheckoutRoot::prepare(&trusted).unwrap();
    let path = root.verified_path().unwrap();
    let journal = CheckoutJournal::new(&path);
    let make_plan = |leaf: &str| {
        prepare_private_checkout(
            &snapshot,
            snapshot.source().commit_id(),
            leaf,
            &[selected(&snapshot, "Docs/Note.md")],
        )
        .unwrap()
    };
    let uncertain_leaf = generate_destination_id().unwrap();
    let plan = make_plan(&uncertain_leaf);
    let digest = plan.digest().to_owned();
    drop(
        journal
            .begin(journal.prepare(plan).unwrap(), &digest)
            .unwrap(),
    );
    let published_leaf = generate_destination_id().unwrap();
    let plan = make_plan(&published_leaf);
    let digest = plan.digest().to_owned();
    let published = execute_private_checkout(&root, plan, &digest).unwrap();
    drop(root);
    // Historical receipts must not reopen or require current copied bodies.
    let copied = path.join(&published_leaf).join("Docs/Note.md");
    fs::remove_file(&copied).unwrap();
    let files = [
        ".checkout-attempts-key",
        ".checkout-attempts.json",
        ".checkout-attempts.lock",
    ];
    let before = files.map(|name| {
        let f = path.join(name);
        (
            fs::read(&f).unwrap(),
            fs::metadata(f).unwrap().modified().unwrap(),
        )
    });
    let history = read_private_checkout_attempts(&trusted).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].destination_id(), uncertain_leaf);
    assert_eq!(history[0].publication(), CheckoutPublication::Uncertain);
    assert_eq!(history[0].readback(), CheckoutReadbackStatus::NotObserved);
    assert_eq!(history[1], published);
    assert!(!copied.exists());
    let after = files.map(|name| {
        let f = path.join(name);
        (
            fs::read(&f).unwrap(),
            fs::metadata(f).unwrap().modified().unwrap(),
        )
    });
    assert_eq!(before, after);
    fs::remove_file(path.join(".checkout-attempts.lock")).unwrap();
    assert!(read_private_checkout_attempts(&trusted).is_err());
    assert!(!path.join(".checkout-attempts.lock").exists());
}

#[test]
fn publication_cannot_recreate_deleted_lock_or_modify_old_receipt() {
    use rescue_core::{
        checkout_private_root::PrivateCheckoutRoot,
        git_checkout_journal::{
            execute_private_checkout, generate_destination_id, read_private_checkout_attempts,
        },
    };
    let dir = tempdir().unwrap();
    let trusted = private_parent(dir.path());
    let (_, snapshot) = fixture(dir.path());
    let root = PrivateCheckoutRoot::prepare(&trusted).unwrap();
    let path = root.verified_path().unwrap();
    let plan_for = |leaf: &str| {
        prepare_private_checkout(
            &snapshot,
            snapshot.source().commit_id(),
            leaf,
            &[selected(&snapshot, "Docs/Note.md")],
        )
        .unwrap()
    };
    let first = generate_destination_id().unwrap();
    let plan = plan_for(&first);
    let digest = plan.digest().to_owned();
    execute_private_checkout(&root, plan, &digest).unwrap();
    let receipt = path.join(".checkout-attempts.json");
    let key = path.join(".checkout-attempts-key");
    let before = (fs::read(&receipt).unwrap(), fs::read(&key).unwrap());
    fs::remove_file(path.join(".checkout-attempts.lock")).unwrap();
    let next = generate_destination_id().unwrap();
    let plan = plan_for(&next);
    let digest = plan.digest().to_owned();
    assert!(execute_private_checkout(&root, plan, &digest).is_err());
    assert!(read_private_checkout_attempts(&trusted).is_err());
    assert!(!path.join(".checkout-attempts.lock").exists());
    assert!(!path.join(&next).exists());
    assert_eq!(
        before,
        (fs::read(&receipt).unwrap(), fs::read(&key).unwrap())
    );
}
