#![cfg(feature = "remote-https")]
use rescue_core::{
    git_fetch_transport::prepare_public_fetch_request, git_remote::parse_advertisement,
};

const AD: &[u8] = include_bytes!("fixtures/upload-pack/advertisement.bin");
const OID: &str = include_str!("fixtures/upload-pack/oid.txt");

#[test]
fn public_pack_request_is_bound_to_exact_reviewed_branch_tip() {
    let refs = parse_advertisement(AD).unwrap();
    let branch = refs.default_branch.as_deref().unwrap();
    let expected = OID.trim();
    let prepared = prepare_public_fetch_request("owner", "repo", &refs, branch, expected).unwrap();
    assert_eq!(
        prepared.endpoint(),
        "https://github.com/owner/repo.git/git-upload-pack"
    );
    assert_eq!(prepared.request().object_id(), expected);
    assert!(prepare_public_fetch_request("owner", "repo", &refs, branch, &"0".repeat(40)).is_err());
    assert!(prepare_public_fetch_request("owner", "repo", &refs, "missing", expected).is_err());
}
#[test]
fn public_pack_request_rejects_non_github_or_injected_destinations() {
    let refs = parse_advertisement(AD).unwrap();
    let branch = refs.default_branch.as_deref().unwrap();
    for repo in [
        "https://evil.test/secret",
        "x?service=git-receive-pack",
        "../x",
        "x@bad",
    ] {
        assert!(prepare_public_fetch_request("owner", repo, &refs, branch, OID.trim()).is_err());
    }
}

#[test]
fn malformed_reviewed_tip_fails_before_public_network_fetch() {
    let result = rescue_core::git_fetch_transport::fetch_public_pack(
        "owner",
        "repo",
        "main",
        "not-a-reviewed-oid",
    );
    assert!(matches!(result, Err(error) if error.to_string().contains("invalid reviewed")));
}

#[test]
fn shallow_public_request_requires_fresh_capability_and_reviewed_tip() {
    use rescue_core::git_fetch_transport::prepare_public_shallow_fetch_request;
    let ad = include_bytes!("fixtures/upload-pack/shallow-advertisement.bin");
    let oid = include_str!("fixtures/upload-pack/shallow-oid.txt").trim();
    let prepared = prepare_public_shallow_fetch_request("owner", "repo", ad, "main", oid).unwrap();
    assert_eq!(
        prepared.endpoint(),
        "https://github.com/owner/repo.git/git-upload-pack"
    );
    assert!(prepared.request().is_shallow());
    assert_eq!(
        prepared.request().as_bytes(),
        include_bytes!("fixtures/upload-pack/shallow-request.bin")
    );
    let bad = String::from_utf8(ad.to_vec())
        .unwrap()
        .replace(" shallow ", " shallox ");
    assert!(
        prepare_public_shallow_fetch_request("owner", "repo", bad.as_bytes(), "main", oid).is_err()
    );
    assert!(prepare_public_shallow_fetch_request("owner", "repo", ad, "main", OID.trim()).is_err());
    assert!(prepare_public_shallow_fetch_request("owner", "../repo", ad, "main", oid).is_err());
}

#[test]
fn invalid_shallow_review_fails_before_public_network_fetch() {
    let result = rescue_core::git_fetch_transport::fetch_public_shallow_pack(
        "owner",
        "repo",
        "main",
        "not-a-reviewed-oid",
    );
    assert!(matches!(result, Err(error) if error.to_string().contains("invalid reviewed")));
}
