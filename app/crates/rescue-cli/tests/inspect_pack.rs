#[cfg(unix)]
use std::fs;
use std::{
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

#[cfg(unix)]
const RESPONSE: &[u8] = include_bytes!("../../rescue-core/tests/fixtures/upload-pack/response.bin");
const OID: &str = include_str!("../../rescue-core/tests/fixtures/upload-pack/oid.txt");

fn run(store: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn invalid_public_pack_arguments_fail_before_discovery() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("nonexistent-store");
    for (owner, repo, branch, oid, expected) in [
        (
            "https://github.com",
            "repo",
            "main",
            OID.trim(),
            "enter GitHub",
        ),
        ("owner", "repo/other", "main", OID.trim(), "enter GitHub"),
        (
            "owner",
            "repo",
            "main~1",
            OID.trim(),
            "invalid reviewed Git",
        ),
        ("owner", "repo", "main", "invalid", "invalid reviewed Git"),
        (
            "owner",
            "repo",
            "main",
            "0000000000000000000000000000000000000000",
            "invalid reviewed Git",
        ),
    ] {
        let result = run(&store, &["inspect-public-pack", owner, repo, branch, oid]);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(expected));
    }
    assert!(!store.exists());
}

#[cfg(unix)]
#[test]
fn offline_real_upload_pack_fixture_reports_only_verified_count_and_commit() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("nonexistent-store");
    let response = temp.path().join("fixture.bin");
    fs::write(&response, RESPONSE).unwrap();
    let out = run(
        &store,
        &[
            "inspect-pack-response",
            response.to_str().unwrap(),
            OID.trim(),
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Decoded objects: 3"));
    assert!(text.contains(OID.trim()));
    assert!(text.contains("not verified graph closure"));
    assert!(!text.contains("fixture note"));
    assert!(!text.contains("Note.md"));
    assert!(!text.contains("fixture@example.invalid"));
    assert_eq!(fs::read(&response).unwrap(), RESPONSE);
    assert!(!store.exists());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn offline_response_has_no_success_claim_on_bad_checksum_or_wrong_commit() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("nonexistent-store");
    let response = temp.path().join("fixture.bin");
    fs::write(&response, RESPONSE).unwrap();
    for wrong in ["1234567890123456789012345678901234567890", "invalid"] {
        let out = run(
            &store,
            &["inspect-pack-response", response.to_str().unwrap(), wrong],
        );
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    let mut corrupt = RESPONSE.to_vec();
    corrupt[30] ^= 1;
    fs::write(&response, &corrupt).unwrap();
    let out = run(
        &store,
        &[
            "inspect-pack-response",
            response.to_str().unwrap(),
            OID.trim(),
        ],
    );
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(fs::read(&response).unwrap(), corrupt);
    assert!(!store.exists());
}

#[cfg(unix)]
#[test]
fn offline_pack_reader_is_bounded_and_rejects_symlinks() {
    let temp = tempdir().unwrap();
    let store = temp.path().join("nonexistent-store");
    let oversized = temp.path().join("oversized.bin");
    fs::write(
        &oversized,
        vec![0; rescue_core::git_fetch::MAX_PACK_BYTES + 9],
    )
    .unwrap();
    let symlink = temp.path().join("link.bin");
    std::os::unix::fs::symlink(&oversized, &symlink).unwrap();
    for path in [&oversized, &symlink, &temp.path().join("missing.bin")] {
        let out = run(
            &store,
            &["inspect-pack-response", path.to_str().unwrap(), OID.trim()],
        );
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    assert!(!store.exists());
}
