#![cfg(unix)]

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

fn run(store: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args(args)
        .output()
        .unwrap()
}

fn offline(store: &Path, ad: &Path, response: &Path, oid: &str) -> Output {
    run(
        store,
        &[
            "inspect-pack-shallow-tree-response",
            ad.to_str().unwrap(),
            response.to_str().unwrap(),
            "main",
            oid,
        ],
    )
}

#[test]
fn real_shallow_git_fixture_reports_explicit_depth_and_selected_tree_metadata() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let ad = temp.path().join("advertisement.bin");
    let response = temp.path().join("response.bin");
    fs::write(&ad, AD).unwrap();
    fs::write(&response, RESPONSE).unwrap();
    let out = offline(&store, &ad, &response, OID.trim());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Fetch mode: depth-one (shallow)"));
    assert!(text.contains(&format!("Shallow boundary: {}", OID.trim())));
    assert!(text.contains(&format!("Selected commit: {}", OID.trim())));
    assert!(text.contains("Decoded objects: 3"));
    assert!(text.contains("Tree entries (including directories): 1"));
    assert!(text.contains("Eligible Markdown paths: 1"));
    assert!(text.contains("\"Note.md\""));
    assert!(text.contains("not verified parent history"));
    assert!(!text.contains("fixture current note"));
    assert!(!text.contains("fixture prior note"));
    assert!(!text.contains("fixture@example.invalid"));
    assert!(!store.exists());
    assert_eq!(fs::read(&ad).unwrap(), AD);
    assert_eq!(fs::read(&response).unwrap(), RESPONSE);
}

#[test]
fn no_full_history_fallback_or_implicit_tip_change() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let ad = temp.path().join("advertisement.bin");
    let response = temp.path().join("response.bin");
    fs::write(&ad, AD).unwrap();
    fs::write(&response, RESPONSE).unwrap();
    let stale = offline(
        &store,
        &ad,
        &response,
        "1111111111111111111111111111111111111111",
    );
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("review"));
    let no_capability = String::from_utf8(AD.to_vec())
        .unwrap()
        .replace(" shallow ", " shallox ");
    fs::write(&ad, no_capability).unwrap();
    let missing_cap = offline(&store, &ad, &response, OID.trim());
    assert!(!missing_cap.status.success());
    assert!(missing_cap.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing_cap.stderr).contains("shallow"));
    fs::write(&ad, AD).unwrap();
    // Strip the actual shallow boundary and flush while leaving valid NAK+PACK.
    fs::write(&response, &RESPONSE[56..]).unwrap();
    let not_shallow = offline(&store, &ad, &response, OID.trim());
    assert!(!not_shallow.status.success());
    assert!(not_shallow.stdout.is_empty());
    assert!(String::from_utf8_lossy(&not_shallow.stderr).contains("shallow boundary"));
    assert!(!store.exists());
}

#[test]
fn public_shallow_invalid_branch_fails_before_discovery() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("absent-store");
    let result = run(
        &store,
        &[
            "inspect-public-shallow-tree",
            "owner",
            "repo",
            "main~1",
            OID.trim(),
        ],
    );
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid reviewed Git"));
    assert!(!store.exists());
}
