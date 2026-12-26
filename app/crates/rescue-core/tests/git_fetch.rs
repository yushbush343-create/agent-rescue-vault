use rescue_core::git_fetch::{MAX_PACK_BYTES, prepare_branch_fetch, verify_fetch_envelope};
use rescue_core::git_remote::parse_advertisement;

const AD: &[u8] = include_bytes!("fixtures/upload-pack/advertisement.bin");
const REQUEST: &[u8] = include_bytes!("fixtures/upload-pack/request.bin");
const RESPONSE: &[u8] = include_bytes!("fixtures/upload-pack/response.bin");

#[test]
fn real_git_request_and_pack_envelope() {
    let refs = parse_advertisement(AD).unwrap();
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    assert_eq!(request.as_bytes(), REQUEST);
    assert_eq!(
        request.object_id(),
        include_str!("fixtures/upload-pack/oid.txt").trim()
    );
    let pack = verify_fetch_envelope(&request, RESPONSE).unwrap();
    assert_eq!(pack.version(), 2);
    assert_eq!(pack.declared_object_count(), 3);
    assert_eq!(pack.as_bytes(), &RESPONSE[8..]);
    assert!(!format!("{pack:?}").contains("bytes: ["));
}

#[test]
fn unadvertised_branch_or_unsupported_oid_is_rejected() {
    let mut refs = parse_advertisement(AD).unwrap();
    assert!(prepare_branch_fetch(&refs, "unknown").is_err());
    let valid_oid = refs.branches["main"].clone();
    for branch in ["../main", "main.lock", "main\nHEAD", "main~1"] {
        refs.branches.insert(branch.into(), valid_oid.clone());
        assert!(prepare_branch_fetch(&refs, branch).is_err());
    }
    refs.branches.insert("main".into(), "f".repeat(64));
    assert!(prepare_branch_fetch(&refs, "main").is_err());
    refs.branches.insert("main".into(), "0".repeat(40));
    assert!(prepare_branch_fetch(&refs, "main").is_err());
    refs.branches.insert("main".into(), "a\n".repeat(20));
    assert!(prepare_branch_fetch(&refs, "main").is_err());
}

#[test]
fn corrupt_truncated_unexpected_and_excessive_responses_are_rejected() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    for offset in [0, 8, 40, RESPONSE.len() - 1] {
        let mut damaged = RESPONSE.to_vec();
        damaged[offset] ^= 1;
        assert!(verify_fetch_envelope(&request, &damaged).is_err());
    }
    for end in [0, 7, 8, 16, RESPONSE.len() - 1] {
        assert!(verify_fetch_envelope(&request, &RESPONSE[..end]).is_err());
    }
    let mut appended = RESPONSE.to_vec();
    appended.push(0);
    assert!(verify_fetch_envelope(&request, &appended).is_err());
    assert!(verify_fetch_envelope(&request, b"0008NAK\n0000").is_err());
    assert!(verify_fetch_envelope(&request, &vec![0; MAX_PACK_BYTES + 9]).is_err());
}

#[test]
fn checksummed_but_invalid_pack_header_is_rejected() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    for (offset, replacement) in [(12, [0, 0, 0, 7]), (16, [0, 0, 0, 0]), (16, [255; 4])] {
        let mut damaged = RESPONSE.to_vec();
        damaged[offset..offset + 4].copy_from_slice(&replacement);
        let end = damaged.len() - 20;
        let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
        hasher.update(&damaged[8..end]);
        damaged[end..].copy_from_slice(hasher.try_finalize().unwrap().as_slice());
        assert!(verify_fetch_envelope(&request, &damaged).is_err());
    }
}
