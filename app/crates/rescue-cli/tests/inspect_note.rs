#![cfg(unix)]

use rescue_core::{
    git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
    git_note_review::GitNoteSelection,
    git_public_snapshot::PublicGitNoteCandidate,
};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

const AD: &[u8] =
    include_bytes!("../../rescue-core/tests/fixtures/upload-pack/shallow-advertisement.bin");
const RESPONSE: &[u8] =
    include_bytes!("../../rescue-core/tests/fixtures/upload-pack/shallow-response.bin");
const OID: &str = include_str!("../../rescue-core/tests/fixtures/upload-pack/shallow-oid.txt");
const BLOB: &str = "f1613c438267cc9e34d1b3f0b232e090ceb749f0";

fn run(store: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args(args)
        .output()
        .unwrap()
}

fn offline(store: &Path, ad: &Path, response: &Path, oid: &str, path: &str, blob: &str) -> Output {
    run(
        store,
        &[
            "inspect-pack-shallow-note-response",
            ad.to_str().unwrap(),
            response.to_str().unwrap(),
            "fixture-owner",
            "fixture-repo",
            "main",
            oid,
            path,
            blob,
        ],
    )
}

#[test]
fn offline_shallow_note_reports_typed_local_origin_and_exact_metadata_only() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let ad = root.path().join("ad.bin");
    let response = root.path().join("response.bin");
    fs::write(&ad, AD).unwrap();
    fs::write(&response, RESPONSE).unwrap();

    let request = prepare_shallow_branch_fetch(AD, "main").unwrap();
    let pack = decode_fetch_pack(
        &request,
        &verify_fetch_envelope(&request, RESPONSE).unwrap(),
    )
    .unwrap();
    let review = PublicGitNoteCandidate::from_local_snapshot(
        pack,
        GitNoteSelection {
            owner: "fixture-owner",
            repo: "fixture-repo",
            branch: "main",
            commit_id: OID.trim(),
            path: "Note.md",
            blob_id: BLOB,
        },
    )
    .unwrap();
    let review = review.review();

    let result = offline(&store, &ad, &response, OID.trim(), "Note.md", BLOB);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("Origin: LocalSnapshot"));
    assert!(!text.contains("PublicGitHubShallowFetch"));
    assert!(text.contains("Source: \"fixture-owner\"/\"fixture-repo\""));
    assert!(text.contains("Branch: \"main\""));
    assert!(text.contains(&format!("Commit: {}", review.source().commit_id())));
    assert!(text.contains(&format!("Root tree: {}", review.source().root_tree_id())));
    assert!(text.contains("Path: \"Note.md\""));
    assert!(text.contains(&format!("Blob: {BLOB}")));
    assert!(text.contains(&format!("Byte count: {}", review.byte_count())));
    assert!(text.contains(&format!("Review digest: {}", review.digest())));
    assert!(text.contains("not approval"));
    assert!(!text.contains("fixture current note"));
    assert!(!text.contains("fixture prior note"));
    assert!(!text.contains("fixture@example.invalid"));
    assert_eq!(fs::read(&ad).unwrap(), AD);
    assert_eq!(fs::read(&response).unwrap(), RESPONSE);
    assert!(!store.exists());
}

#[test]
fn malformed_public_selection_fails_before_connection() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    for (owner, repo, branch, oid, path, blob, expected) in [
        (
            "owner",
            "repo",
            "main",
            OID.trim(),
            "../Note.md",
            BLOB,
            "invalid reviewed Git Markdown path",
        ),
        (
            "owner",
            "repo",
            "main",
            OID.trim(),
            "Note.md",
            "bad",
            "invalid reviewed Git blob ID",
        ),
        (
            "owner",
            "repo",
            "main",
            OID.trim(),
            "Note.md",
            "0000000000000000000000000000000000000000",
            "invalid reviewed Git blob ID",
        ),
        (
            "owner",
            "repo",
            "main~1",
            OID.trim(),
            "Note.md",
            BLOB,
            "invalid reviewed Git branch",
        ),
        (
            "owner",
            "repo",
            "main",
            "bad",
            "Note.md",
            BLOB,
            "invalid reviewed Git commit ID",
        ),
        (
            "https://github.com",
            "repo",
            "main",
            OID.trim(),
            "Note.md",
            BLOB,
            "enter GitHub",
        ),
    ] {
        let result = run(
            &store,
            &["inspect-public-note", owner, repo, branch, oid, path, blob],
        );
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(expected));
    }
    assert!(!store.exists());
}

#[test]
fn wrong_offline_path_blob_or_tip_never_report_success_or_create_state() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let ad = root.path().join("ad.bin");
    let response = root.path().join("response.bin");
    fs::write(&ad, AD).unwrap();
    fs::write(&response, RESPONSE).unwrap();
    for (oid, path, blob) in [
        ("1111111111111111111111111111111111111111", "Note.md", BLOB),
        (OID.trim(), "note.md", BLOB),
        (
            OID.trim(),
            "Note.md",
            "1111111111111111111111111111111111111111",
        ),
    ] {
        let out = offline(&store, &ad, &response, oid, path, blob);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    assert!(!store.exists());
}
