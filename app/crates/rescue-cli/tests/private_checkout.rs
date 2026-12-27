#![cfg(any(target_os = "linux", target_os = "android"))]

use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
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
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    result.stdout
}
fn value(repo: &Path, args: &[&str]) -> String {
    String::from_utf8(git(repo, args, b""))
        .unwrap()
        .trim()
        .to_owned()
}
struct Fixture {
    repo: PathBuf,
    ad: PathBuf,
    response: PathBuf,
    tip: String,
    note: String,
    second: String,
}
fn fixture(root: &Path) -> Fixture {
    let repo = root.join("fixture-repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-qb", "main", "--object-format=sha1"], b"");
    fs::create_dir(repo.join("Docs")).unwrap();
    fs::write(repo.join("Docs/Note.md"), b"private selected body\r\n").unwrap();
    fs::write(repo.join("Docs/Second.md"), "second UTF-8 ñ\n").unwrap();
    fs::write(repo.join("Other.md"), b"unselected note\n").unwrap();
    git(&repo, &["add", "."], b"");
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "fixture"],
        b"",
    );
    let tip = value(&repo, &["rev-parse", "HEAD"]);
    let note = value(&repo, &["rev-parse", "HEAD:Docs/Note.md"]);
    let second = value(&repo, &["rev-parse", "HEAD:Docs/Second.md"]);
    let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
    ad.extend(git(
        &repo,
        &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
        b"",
    ));
    let request = format!("003awant {tip} shallow\n000ddeepen 1\n00000009done\n");
    let response = git(
        &repo,
        &["upload-pack", "--stateless-rpc", "."],
        request.as_bytes(),
    );
    let ad_path = root.join("ad.bin");
    let response_path = root.join("response.bin");
    fs::write(&ad_path, ad).unwrap();
    fs::write(&response_path, response).unwrap();
    Fixture {
        repo,
        ad: ad_path,
        response: response_path,
        tip,
        note,
        second,
    }
}
fn start(store: &Path, f: &Fixture, command: &str, dest: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_rescue-cli"));
    c.arg(store).args([
        command,
        f.ad.to_str().unwrap(),
        f.response.to_str().unwrap(),
        "fixture-owner",
        "fixture-repo",
        "main",
        &f.tip,
        dest,
    ]);
    c
}
fn preview(store: &Path, f: &Fixture, dest: &str, selections: &[&str]) -> Output {
    start(store, f, "preview-pack-private-checkout", dest)
        .args(selections)
        .output()
        .unwrap()
}
fn materialize(store: &Path, f: &Fixture, dest: &str, parent: &Path, digest: &str) -> Command {
    let mut c = start(store, f, "materialize-pack-private-checkout", dest);
    c.arg(parent)
        .arg(digest)
        .args(["Docs/Note.md", &f.note, "Docs/Second.md", &f.second]);
    c
}
fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn private_parent(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}
fn digest(text: &str) -> &str {
    text.lines()
        .find_map(|line| line.strip_prefix("Review digest: "))
        .unwrap()
}

#[test]
fn preview_then_exact_approved_subset_copies_only_selected_notes_to_isolated_parent() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let parent = private_parent(root.path(), "isolated-parent");
    let f = fixture(root.path());
    let orig_index = fs::read(f.repo.join(".git/index")).unwrap();
    let orig_ad = fs::read(&f.ad).unwrap();
    let orig_response = fs::read(&f.response).unwrap();
    let text = success(preview(
        &store,
        &f,
        "copy",
        &["Docs/Note.md", &f.note, "Docs/Second.md", &f.second],
    ));
    assert!(text.contains("partial historical Markdown subset"));
    assert!(text.contains("Origin: LocalSnapshot"));
    assert!(text.contains("Selected notes: 2"));
    assert!(text.contains("Selected bytes: 39"));
    assert!(text.contains("not full Git checkout"));
    assert!(text.contains("no writes"));
    assert!(!text.contains("Docs/Note.md"));
    assert!(!text.contains("private selected body"));
    assert!(!text.contains("isolated-parent"));
    let reversed = success(preview(
        &store,
        &f,
        "copy",
        &["Docs/Second.md", &f.second, "Docs/Note.md", &f.note],
    ));
    assert_eq!(digest(&text), digest(&reversed));
    assert!(!parent.join("copy").exists());
    let bad = materialize(&store, &f, "copy", &parent, &"0".repeat(64))
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(bad.stdout.is_empty());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    let output = success(
        materialize(&store, &f, "copy", &parent, digest(&text))
            .output()
            .unwrap(),
    );
    assert!(output.contains("Published isolated private Markdown subset"));
    assert!(output.contains("Durability confirmed: true"));
    assert!(!output.contains("private selected body"));
    assert!(!output.contains("Docs/Note.md"));
    assert_eq!(
        fs::read(parent.join("copy/Docs/Note.md")).unwrap(),
        b"private selected body\r\n"
    );
    assert_eq!(
        fs::read(parent.join("copy/Docs/Second.md")).unwrap(),
        "second UTF-8 ñ\n".as_bytes()
    );
    assert!(!parent.join("copy/.git").exists());
    assert!(!parent.join("copy/Other.md").exists());
    assert!(parent.join("copy/.agent-rescue-checkout.json").is_file());
    assert_eq!(fs::read(&f.ad).unwrap(), orig_ad);
    assert_eq!(fs::read(&f.response).unwrap(), orig_response);
    assert_eq!(fs::read(f.repo.join(".git/index")).unwrap(), orig_index);
    assert_eq!(value(&f.repo, &["rev-parse", "HEAD"]), f.tip);
    assert!(!store.exists());
}

#[test]
fn wrong_selection_and_parent_alias_vault_checkout_or_shared_parent_refused() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let parent = private_parent(root.path(), "parent");
    let f = fixture(root.path());
    for selections in [
        vec!["Docs/Note.md"],
        vec!["../Note.md", &f.note],
        vec!["Docs/Note.md", &f.second],
        vec!["Docs/Note.md", &f.note, "Docs/Note.md", &f.note],
    ] {
        let out = preview(&store, &f, "copy", &selections);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    let text = success(preview(
        &store,
        &f,
        "copy",
        &["Docs/Note.md", &f.note, "Docs/Second.md", &f.second],
    ));
    let symlink = root.path().join("alias");
    std::os::unix::fs::symlink(&parent, &symlink).unwrap();
    let source_subdir = private_parent(&f.repo, "would-be-rehearsal");
    let vault = private_parent(root.path(), "vault");
    fs::create_dir(vault.join(".obsidian")).unwrap();
    let shared = root.path().join("shared");
    fs::create_dir(&shared).unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
    for invalid in [&symlink, &source_subdir, &vault, &shared] {
        let out = materialize(&store, &f, "copy", invalid, digest(&text))
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "unexpected write under {}",
            invalid.display()
        );
        assert!(out.stdout.is_empty());
        assert!(!invalid.join("copy").exists());
    }
    assert!(!store.exists());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
}

#[test]
fn concurrent_same_destination_only_one_publish_and_no_overwrite_or_stage_leftovers() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let parent = private_parent(root.path(), "isolated");
    let f = fixture(root.path());
    let text = success(preview(
        &store,
        &f,
        "race",
        &["Docs/Note.md", &f.note, "Docs/Second.md", &f.second],
    ));
    let first = materialize(&store, &f, "race", &parent, digest(&text))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let second = materialize(&store, &f, "race", &parent, digest(&text))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let results = [
        first.wait_with_output().unwrap(),
        second.wait_with_output().unwrap(),
    ];
    assert_eq!(results.iter().filter(|o| o.status.success()).count(), 1);
    assert!(
        results
            .iter()
            .filter(|o| !o.status.success())
            .all(|o| o.stdout.is_empty())
    );
    assert_eq!(
        fs::read(parent.join("race/Docs/Note.md")).unwrap(),
        b"private selected body\r\n"
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    let out = materialize(&store, &f, "race", &parent, digest(&text))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    assert!(!store.exists());
}

#[test]
fn published_subset_readback_is_count_only_and_detects_tampering_without_repairs() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let parent = private_parent(root.path(), "isolated");
    let f = fixture(root.path());
    let text = success(preview(
        &store,
        &f,
        "checked",
        &["Docs/Note.md", &f.note, "Docs/Second.md", &f.second],
    ));
    let reviewed = digest(&text);
    success(
        materialize(&store, &f, "checked", &parent, reviewed)
            .output()
            .unwrap(),
    );
    let verify = |given: &str| {
        start(&store, &f, "verify-pack-private-checkout", "checked")
            .arg(&parent)
            .arg(given)
            .args(["Docs/Note.md", &f.note, "Docs/Second.md", &f.second])
            .output()
            .unwrap()
    };
    let subset = parent.join("checked");
    let manifest = subset.join(".agent-rescue-checkout.json");
    let manifest_before = fs::read(&manifest).unwrap();
    let note = subset.join("Docs/Note.md");
    let note_before = fs::read(&note).unwrap();
    let result = success(verify(reviewed));
    assert!(result.contains("Verified selected notes: 2"));
    assert!(result.contains("Verified note bytes: 39"));
    assert!(result.contains("Verified directories: 2"));
    assert!(result.contains("Manifest: exact match"));
    assert!(result.contains("not full Git checkout"));
    assert!(!result.contains("Docs/Note.md"));
    assert!(!result.contains("private selected body"));
    assert!(!result.contains("fixture-owner"));
    assert_eq!(fs::read(&manifest).unwrap(), manifest_before);
    assert_eq!(fs::read(&note).unwrap(), note_before);
    assert!(!store.exists());
    assert!(!verify(&"0".repeat(64)).status.success());
    fs::write(&note, b"tampered").unwrap();
    let failed = verify(reviewed);
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty());
    assert_eq!(fs::read(&note).unwrap(), b"tampered");
    fs::write(&note, &note_before).unwrap();
    fs::write(subset.join("Extra.md"), b"unsolicited").unwrap();
    let failed = verify(reviewed);
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty());
    assert_eq!(fs::read(subset.join("Extra.md")).unwrap(), b"unsolicited");
    assert_eq!(fs::read(&manifest).unwrap(), manifest_before);
    assert!(!store.exists());
}

#[test]
fn readback_rejects_distinct_reviewed_subset_or_wrong_destination_without_private_path_disclosure()
{
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let parent = private_parent(root.path(), "private-root");
    let f = fixture(root.path());
    let review = success(preview(
        &store,
        &f,
        "published",
        &["Docs/Note.md", &f.note, "Docs/Second.md", &f.second],
    ));
    success(
        materialize(&store, &f, "published", &parent, digest(&review))
            .output()
            .unwrap(),
    );
    let output = parent.join("published");
    let manifest = fs::read(output.join(".agent-rescue-checkout.json")).unwrap();
    let original_note = fs::read(output.join("Docs/Note.md")).unwrap();

    // A different valid selection regenerates its own digest, but cannot
    // verify the original two-note directory even using its own digest.
    let single = success(preview(&store, &f, "published", &["Docs/Note.md", &f.note]));
    let out = start(&store, &f, "verify-pack-private-checkout", "published")
        .arg(&parent)
        .arg(digest(&single))
        .args(["Docs/Note.md", &f.note])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let error = String::from_utf8_lossy(&out.stderr);
    for forbidden in [
        "Docs/Note.md",
        "Docs/Second.md",
        "private-root",
        "private selected body",
        "fixture-owner",
    ] {
        assert!(
            !error.contains(forbidden),
            "private metadata escaped: {forbidden}"
        );
    }

    let wrong_dest = start(&store, &f, "verify-pack-private-checkout", "private-other")
        .arg(&parent)
        .arg(digest(&review))
        .args(["Docs/Note.md", &f.note, "Docs/Second.md", &f.second])
        .output()
        .unwrap();
    assert!(!wrong_dest.status.success());
    assert!(wrong_dest.stdout.is_empty());
    assert!(!parent.join("private-other").exists());

    assert_eq!(
        fs::read(output.join(".agent-rescue-checkout.json")).unwrap(),
        manifest
    );
    assert_eq!(
        fs::read(output.join("Docs/Note.md")).unwrap(),
        original_note
    );
    assert!(!store.exists());
}
