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
fn genuine_journal_record_rejects_tampered_status_and_unsafe_storage_without_rewrite() {
    use rescue_core::{
        checkout_private_root::PrivateCheckoutRoot,
        git_checkout_journal::{
            CheckoutJournal, CheckoutPublication, CheckoutReadbackStatus, generate_destination_id,
        },
    };
    let dir = tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o700)).unwrap();
    let authority = PrivateCheckoutRoot::prepare(&app).unwrap();
    let parent = authority.verified_path().unwrap();
    let (repo, snap) = fixture(dir.path());
    let journal = CheckoutJournal::new(&parent);
    let leaf = generate_destination_id().unwrap();
    let make = || {
        prepare_private_checkout(
            &snap,
            snap.source().commit_id(),
            &leaf,
            &[selected(&snap, "Docs/Note.md")],
        )
        .unwrap()
    };
    let plan = make();
    let digest = plan.digest().to_owned();
    let authorization = journal
        .begin(journal.prepare(plan).unwrap(), &digest)
        .unwrap();
    drop(authorization); // no worker executed
    let state = parent.join(".checkout-attempts.json");
    let key = parent.join(".checkout-attempts-key");
    let original = fs::read(&state).unwrap();
    let record = journal.attempts().unwrap();
    assert_eq!(record[0].publication(), CheckoutPublication::Uncertain);
    assert_eq!(record[0].readback(), CheckoutReadbackStatus::NotObserved);
    let raw = String::from_utf8(original.clone()).unwrap();
    for marker in [
        "fixture-owner",
        "fixture-repo",
        "Docs/Note.md",
        "exact nested note",
        repo.to_str().unwrap(),
    ] {
        assert!(!raw.contains(marker));
    }
    for (field, value) in [
        ("publication", "reported_published_durability_confirmed"),
        ("readback", "exact_subset_observed"),
        ("destination_id", "subset-11111111111111111111111111111111"),
    ] {
        let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
        changed["attempts"][0][field] = value.into();
        let bytes = serde_json::to_vec(&changed).unwrap();
        fs::write(&state, &bytes).unwrap();
        assert!(CheckoutJournal::new(&parent).attempts().is_err());
        assert!(
            journal
                .begin(journal.prepare(make()).unwrap(), &digest)
                .is_err()
        );
        assert_eq!(fs::read(&state).unwrap(), bytes);
        assert!(!parent.join(&leaf).exists());
        fs::write(&state, &original).unwrap();
    }
    for path in [&key, &state] {
        let bytes = fs::read(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(journal.attempts().is_err());
        assert!(
            journal
                .begin(journal.prepare(make()).unwrap(), &digest)
                .is_err()
        );
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(journal.attempts().unwrap(), record);
    assert_eq!(fs::read(&state).unwrap(), original);
    assert_eq!(
        value(&repo, &["rev-parse", "HEAD"]),
        snap.source().commit_id()
    );
    assert!(git(&repo, &["status", "--porcelain"], b"").is_empty());
}
