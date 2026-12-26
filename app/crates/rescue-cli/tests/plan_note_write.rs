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
