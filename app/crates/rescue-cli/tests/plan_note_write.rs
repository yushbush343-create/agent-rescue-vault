#![cfg(unix)]

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

const AUTHOR: &str = "Fixture Writer";
const EMAIL: &str = "private@example.invalid";
const SECONDS: &str = "1700000000";
const TIMEZONE: &str = "+0000";
const MESSAGE: &[u8] = b"private commit message";
const REPLACEMENT: &[u8] = b"private exact replacement note\r\n";

fn git(repo: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "QA")
        .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
        .env("GIT_COMMITTER_NAME", "QA")
        .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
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
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
fn git_value(repo: &Path, args: &[&str], input: &[u8]) -> String {
    String::from_utf8(git(repo, args, input))
        .unwrap()
        .trim()
        .to_owned()
}
struct Fixture {
    repo: PathBuf,
    ad: PathBuf,
    response: PathBuf,
    replacement: PathBuf,
    message: PathBuf,
    author: PathBuf,
    oid: String,
    old_blob: String,
    old_tree: String,
}
fn fixture(root: &Path) -> Fixture {
    let repo = root.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-qb", "main", "--object-format=sha1"], b"");
    fs::create_dir(repo.join("Docs")).unwrap();
    fs::write(repo.join("Docs/Note.md"), b"previous private note\n").unwrap();
    fs::write(repo.join("Docs/Other.md"), b"sibling note\n").unwrap();
    fs::write(repo.join("Top.md"), b"top note\n").unwrap();
    git(&repo, &["add", "."], b"");
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "fixture"],
        b"",
    );
    let oid = git_value(&repo, &["rev-parse", "HEAD"], b"");
    let old_blob = git_value(&repo, &["rev-parse", "HEAD:Docs/Note.md"], b"");
    let old_tree = git_value(&repo, &["rev-parse", "HEAD^{tree}"], b"");
    let mut ad_bytes = b"001e# service=git-upload-pack\n0000".to_vec();
    ad_bytes.extend(git(
        &repo,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    ));
    let request = format!("003awant {oid} shallow\n000ddeepen 1\n00000009done\n");
    let response_bytes = git(
        &repo,
        &["upload-pack", "--stateless-rpc", "."],
        request.as_bytes(),
    );
    let ad = root.join("ad.bin");
    let response = root.join("response.bin");
    let replacement = root.join("replacement.md");
    let message = root.join("message.txt");
    let author = root.join("author.txt");
    fs::write(
        &author,
        format!("{AUTHOR}\n{EMAIL}\n{SECONDS}\n{TIMEZONE}\n"),
    )
    .unwrap();
    fs::write(&ad, ad_bytes).unwrap();
    fs::write(&response, response_bytes).unwrap();
    fs::write(&replacement, REPLACEMENT).unwrap();
    fs::write(&message, MESSAGE).unwrap();
    Fixture {
        repo,
        ad,
        response,
        replacement,
        message,
        author,
        oid,
        old_blob,
        old_tree,
    }
}

fn run(store: &Path, f: &Fixture, oid: &str, path: &str, blob: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args([
            "plan-pack-shallow-note-write",
            f.ad.to_str().unwrap(),
            f.response.to_str().unwrap(),
            "fixture-owner",
            "fixture-repo",
            "main",
            oid,
            path,
            blob,
            f.replacement.to_str().unwrap(),
            f.author.to_str().unwrap(),
            f.message.to_str().unwrap(),
        ])
        .output()
        .unwrap()
}

fn append_tree_entry(tree: &mut Vec<u8>, mode: &str, name: &str, oid: &str) {
    tree.extend(format!("{mode} {name}\0").as_bytes());
    for i in (0..40).step_by(2) {
        tree.push(u8::from_str_radix(&oid[i..i + 2], 16).unwrap());
    }
}

#[test]
fn real_git_fixture_canonical_objects_match_and_metadata_only_no_mutations() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let f = fixture(root.path());
    let index = fs::read(f.repo.join(".git/index")).unwrap();
    let before_ad = fs::read(&f.ad).unwrap();
    let before_response = fs::read(&f.response).unwrap();
    let count = git_value(&f.repo, &["count-objects", "-v"], b"");

    // Independent canonical object IDs via Git's own hash-object, without
    // -w and without invoking an automatic commit or mutating the index.
    let new_blob = git_value(&f.repo, &["hash-object", "--stdin"], REPLACEMENT);
    let sibling_blob = git_value(&f.repo, &["rev-parse", "HEAD:Docs/Other.md"], b"");
    let top_blob = git_value(&f.repo, &["rev-parse", "HEAD:Top.md"], b"");
    let mut docs = vec![];
    append_tree_entry(&mut docs, "100644", "Note.md", &new_blob);
    append_tree_entry(&mut docs, "100644", "Other.md", &sibling_blob);
    let docs_tree = git_value(&f.repo, &["hash-object", "-t", "tree", "--stdin"], &docs);
    let mut tree = vec![];
    append_tree_entry(&mut tree, "40000", "Docs", &docs_tree);
    append_tree_entry(&mut tree, "100644", "Top.md", &top_blob);
    let new_tree = git_value(&f.repo, &["hash-object", "-t", "tree", "--stdin"], &tree);
    let identity = format!("{AUTHOR} <{EMAIL}> {SECONDS} {TIMEZONE}");
    let commit = format!(
        "tree {new_tree}\nparent {}\nauthor {identity}\ncommitter {identity}\n\n{}\n",
        f.oid,
        String::from_utf8_lossy(MESSAGE)
    );
    let new_commit = git_value(
        &f.repo,
        &["hash-object", "-t", "commit", "--stdin"],
        commit.as_bytes(),
    );

    let output = run(&store, &f, &f.oid, "Docs/Note.md", &f.old_blob);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("not approval, remote attestation or execution"));
    assert!(text.contains("Source labels: \"fixture-owner\"/\"fixture-repo\""));
    assert!(text.contains("Path: \"Docs/Note.md\""));
    assert!(text.contains(&format!("Old commit: {}", f.oid)));
    assert!(text.contains(&format!("Proposed commit: {new_commit}")));
    assert!(text.contains(&format!("Old root tree: {}", f.old_tree)));
    assert!(text.contains(&format!("Proposed root tree: {new_tree}")));
    assert!(text.contains(&format!("Old blob: {}", f.old_blob)));
    assert!(text.contains(&format!("Proposed blob: {new_blob}")));
    assert!(text.contains("Generated objects: 4"));
    assert!(text.contains(&format!("Replacement bytes: {}", REPLACEMENT.len())));
    assert!(text.contains("Force: false; delete: false; create: false"));
    let digest = text
        .lines()
        .find_map(|line| line.strip_prefix("Plan digest: "))
        .unwrap();
    assert_eq!(digest.len(), 64);
    assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
    let repeat = run(&store, &f, &f.oid, "Docs/Note.md", &f.old_blob);
    assert!(repeat.status.success());
    assert_eq!(repeat.stdout, text.as_bytes());
    for secret in [
        AUTHOR,
        EMAIL,
        "private commit message",
        "private exact replacement",
        "previous private note",
        "replacement.md",
        "message.txt",
        "author.txt",
    ] {
        assert!(!text.contains(secret), "unexpected disclosure: {secret}");
    }
    assert_eq!(fs::read(&f.ad).unwrap(), before_ad);
    assert_eq!(fs::read(&f.response).unwrap(), before_response);
    assert_eq!(fs::read(&f.replacement).unwrap(), REPLACEMENT);
    assert_eq!(fs::read(&f.message).unwrap(), MESSAGE);
    assert_eq!(
        fs::read(&f.author).unwrap(),
        format!("{AUTHOR}\n{EMAIL}\n{SECONDS}\n{TIMEZONE}\n").as_bytes()
    );
    assert_eq!(fs::read(f.repo.join(".git/index")).unwrap(), index);
    assert_eq!(git_value(&f.repo, &["rev-parse", "HEAD"], b""), f.oid);
    assert_eq!(git_value(&f.repo, &["count-objects", "-v"], b""), count);
    assert_eq!(
        fs::read(f.repo.join("Docs/Note.md")).unwrap(),
        b"previous private note\n"
    );
    assert!(!store.exists());
}

#[test]
fn stale_tip_blob_unsafe_path_invalid_metadata_or_body_fails_without_partial_output() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let f = fixture(root.path());
    let wrong = "1111111111111111111111111111111111111111";
    for (oid, path, blob) in [
        (wrong, "Docs/Note.md", f.old_blob.as_str()),
        (f.oid.as_str(), "../Note.md", f.old_blob.as_str()),
        (f.oid.as_str(), "Docs/Note.md", wrong),
    ] {
        let output = run(&store, &f, oid, path, blob);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    for invalid in [
        format!("{AUTHOR}\n{EMAIL}\nnot-a-time\n{TIMEZONE}"),
        format!("{AUTHOR}\n{EMAIL}\n{SECONDS}\n{TIMEZONE}\nextra"),
        "x".repeat(1025),
    ] {
        fs::write(&f.author, invalid).unwrap();
        let output = run(&store, &f, &f.oid, "Docs/Note.md", &f.old_blob);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    fs::write(
        &f.author,
        format!("{AUTHOR}\n{EMAIL}\n{SECONDS}\n{TIMEZONE}"),
    )
    .unwrap();
    for invalid in [
        b"previous private note\n".to_vec(),
        vec![0xff],
        vec![b'x'; 64 * 1024 + 1],
    ] {
        fs::write(&f.replacement, invalid).unwrap();
        let output = run(&store, &f, &f.oid, "Docs/Note.md", &f.old_blob);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    fs::write(&f.replacement, REPLACEMENT).unwrap();
    fs::write(&f.message, vec![b'm'; 513]).unwrap();
    let output = run(&store, &f, &f.oid, "Docs/Note.md", &f.old_blob);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!store.exists());
}

#[test]
fn replacement_symlink_is_not_read_as_an_implicit_document() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let f = fixture(root.path());
    fs::remove_file(&f.replacement).unwrap();
    std::os::unix::fs::symlink(f.repo.join("Top.md"), &f.replacement).unwrap();
    let output = run(&store, &f, &f.oid, "Docs/Note.md", &f.old_blob);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!store.exists());
    assert_eq!(fs::read(f.repo.join("Top.md")).unwrap(), b"top note\n");
}

fn receive_fixture(
    root: &Path,
    f: &Fixture,
) -> (
    PathBuf,
    PathBuf,
    rescue_core::git_receive_rehearsal::LocalReceivePackRehearsal,
) {
    use rescue_core::{
        git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
        git_receive_rehearsal::prepare_local_receive_pack_rehearsal,
        git_write_plan::{
            GitCommitReview, GitNoteWriteSelection, GitWriteLease, prepare_git_note_write_plan,
        },
    };
    let bare = root.join("bare-test-fixture");
    git(
        root,
        &[
            "init",
            "-q",
            "--bare",
            "--object-format=sha1",
            bare.to_str().unwrap(),
        ],
        b"",
    );
    git(
        &bare,
        &[
            "fetch",
            "-q",
            "--no-tags",
            f.repo.to_str().unwrap(),
            "refs/heads/main:refs/heads/main",
        ],
        b"",
    );
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"], b"");
    git(
        &bare,
        &["config", "receive.denyNonFastForwards", "true"],
        b"",
    );
    let ad = fs::read(&f.ad).unwrap();
    let response = fs::read(&f.response).unwrap();
    let request = prepare_shallow_branch_fetch(&ad, "main").unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, &response).unwrap(),
    )
    .unwrap();
    let lease = GitWriteLease {
        owner: "fixture-owner",
        repo: "fixture-repo",
        branch: "main",
        observed_tip: &f.oid,
    };
    let plan = prepare_git_note_write_plan(
        &pack,
        GitNoteWriteSelection {
            owner: lease.owner,
            repo: lease.repo,
            branch: lease.branch,
            reviewed_old_commit: &f.oid,
            path: "Docs/Note.md",
            reviewed_old_blob: &f.old_blob,
        },
        std::str::from_utf8(REPLACEMENT).unwrap(),
        GitCommitReview {
            author_name: AUTHOR,
            author_email: EMAIL,
            unix_seconds: SECONDS.parse().unwrap(),
            timezone: TIMEZONE,
            message: std::str::from_utf8(MESSAGE).unwrap(),
        },
    )
    .unwrap();
    let digest = plan.digest().to_owned();
    let approved = plan.confirm(&digest, lease).unwrap();
    let receive_ad = git(
        &bare,
        &["receive-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    );
    let rehearsal = prepare_local_receive_pack_rehearsal(approved, lease, &receive_ad).unwrap();
    let receive_ad_file = root.join("receive-ad.bin");
    fs::write(&receive_ad_file, receive_ad).unwrap();
    (bare, receive_ad_file, rehearsal)
}

fn verify_report(
    store: &Path,
    f: &Fixture,
    digest: &str,
    receive_ad: &Path,
    report: &Path,
) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args([
            "verify-pack-shallow-note-receive-report",
            f.ad.to_str().unwrap(),
            f.response.to_str().unwrap(),
            "fixture-owner",
            "fixture-repo",
            "main",
            &f.oid,
            "Docs/Note.md",
            &f.old_blob,
            f.replacement.to_str().unwrap(),
            f.author.to_str().unwrap(),
            f.message.to_str().unwrap(),
            digest,
            receive_ad.to_str().unwrap(),
            report.to_str().unwrap(),
        ])
        .output()
        .unwrap()
}

#[test]
fn actual_local_fixture_report_verified_without_executing_receive_pack_in_cli() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let f = fixture(root.path());
    let (bare, receive_ad, rehearsal) = receive_fixture(root.path(), &f);
    // Only this isolated test fixture runs receive-pack. The inspected CLI
    // receives no path to either repository, only the selected packet files.
    let accepted = git(
        &bare,
        &["receive-pack", "--stateless-rpc", "."],
        rehearsal.request_bytes(),
    );
    assert_eq!(
        git_value(&bare, &["rev-parse", "refs/heads/main"], b""),
        rehearsal.new_oid()
    );
    assert_eq!(
        git(
            &bare,
            &["show", &format!("{}:Docs/Note.md", rehearsal.new_oid())],
            b""
        ),
        REPLACEMENT
    );
    let report_file = root.path().join("receive-report.bin");
    fs::write(&report_file, &accepted).unwrap();
    let count = git_value(&bare, &["count-objects", "-v"], b"");
    let output = verify_report(
        &store,
        &f,
        rehearsal.approval_digest(),
        &receive_ad,
        &report_file,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Status: ReportedAccepted"));
    assert!(text.contains("not ref proof or authorization"));
    assert!(text.contains(&format!("Old commit: {}", rehearsal.old_oid())));
    assert!(text.contains(&format!("Proposed commit: {}", rehearsal.new_oid())));
    assert!(text.contains("Reference: \"refs/heads/main\""));
    assert!(text.contains(&format!("Plan digest: {}", rehearsal.approval_digest())));
    assert!(!text.contains("private exact replacement"));
    assert!(!text.contains("private commit message"));
    assert!(!text.contains(EMAIL));
    assert_eq!(
        git_value(&bare, &["rev-parse", "refs/heads/main"], b""),
        rehearsal.new_oid()
    );
    assert_eq!(git_value(&bare, &["count-objects", "-v"], b""), count);
    assert_eq!(git_value(&f.repo, &["rev-parse", "HEAD"], b""), f.oid);
    assert_eq!(fs::read(&report_file).unwrap(), accepted);
    assert!(!store.exists());
}

#[test]
fn real_stale_receive_race_report_is_rejected_and_old_ad_or_digest_mismatch_fail() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let f = fixture(root.path());
    let (bare, receive_ad, rehearsal) = receive_fixture(root.path(), &f);
    git(
        &bare,
        &["receive-pack", "--stateless-rpc", "."],
        rehearsal.request_bytes(),
    );
    // Replay old CAS against changed ref in isolated bare fixture; Git
    // validates stale old ID and returns a per-ref rejected report.
    let rejected = git(
        &bare,
        &["receive-pack", "--stateless-rpc", "."],
        rehearsal.request_bytes(),
    );
    assert_eq!(
        git_value(&bare, &["rev-parse", "refs/heads/main"], b""),
        rehearsal.new_oid()
    );
    let report_file = root.path().join("rejected.bin");
    fs::write(&report_file, &rejected).unwrap();
    let output = verify_report(
        &store,
        &f,
        rehearsal.approval_digest(),
        &receive_ad,
        &report_file,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Status: ReportedRejected"));
    assert!(!text.contains("failed to update ref"));
    let bad_digest = verify_report(&store, &f, &"0".repeat(64), &receive_ad, &report_file);
    assert!(!bad_digest.status.success());
    assert!(bad_digest.stdout.is_empty());
    assert!(String::from_utf8_lossy(&bad_digest.stderr).contains("digest mismatch"));
    let latest_ad = git(
        &bare,
        &["receive-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    );
    let stale_ad = root.path().join("new-receive-ad.bin");
    fs::write(&stale_ad, latest_ad).unwrap();
    let output = verify_report(
        &store,
        &f,
        rehearsal.approval_digest(),
        &stale_ad,
        &report_file,
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("old branch lease changed"));
    // Unexpected report framing never produces a status claim.
    fs::write(&report_file, b"0010unpack ok\n0000").unwrap();
    let output = verify_report(
        &store,
        &f,
        rehearsal.approval_digest(),
        &receive_ad,
        &report_file,
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    fs::write(&report_file, vec![b'x'; 64 * 1024 + 1]).unwrap();
    let output = verify_report(
        &store,
        &f,
        rehearsal.approval_digest(),
        &receive_ad,
        &report_file,
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!store.exists());
}
