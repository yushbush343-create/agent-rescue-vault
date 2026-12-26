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

use rescue_core::git_fetch::{PackObjectKind, decode_fetch_pack};

fn response_with_checksum(mut bytes: Vec<u8>) -> Vec<u8> {
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    hasher.update(&bytes[8..]);
    bytes.extend(hasher.try_finalize().unwrap().as_slice());
    bytes
}

#[test]
fn real_git_pack_objects_match_canonical_ids_and_contents() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let envelope = verify_fetch_envelope(&request, RESPONSE).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    assert_eq!(decoded.object_count(), 3);
    assert_eq!(decoded.wanted_commit(), request.object_id());
    let commit = decoded.get(request.object_id()).unwrap();
    assert_eq!(commit.kind(), PackObjectKind::Commit);
    assert!(commit.as_bytes().ends_with(b"\n\nfixture\n"));
    let tree = decoded
        .get("b5723556a3cf941b97786d0f0b04477fb7c2a158")
        .unwrap();
    assert_eq!(tree.kind(), PackObjectKind::Tree);
    assert!(tree.as_bytes().starts_with(b"100644 Note.md\0"));
    let blob = decoded
        .get("796e90dba6761fd6e44aed9b91fa535a6fb42872")
        .unwrap();
    assert_eq!(blob.kind(), PackObjectKind::Blob);
    assert_eq!(blob.as_bytes(), b"fixture note\n");
    assert!(
        decoded
            .get("1111111111111111111111111111111111111111")
            .is_none()
    );
}

#[test]
fn wanted_commit_must_be_present_and_commit_type() {
    let mut refs = parse_advertisement(AD).unwrap();
    for oid in [
        "1111111111111111111111111111111111111111",
        "796e90dba6761fd6e44aed9b91fa535a6fb42872",
    ] {
        refs.branches.insert("main".into(), oid.into());
        let request = prepare_branch_fetch(&refs, "main").unwrap();
        let envelope = verify_fetch_envelope(&request, RESPONSE).unwrap();
        assert!(decode_fetch_pack(&request, &envelope).is_err());
    }
}

#[test]
fn checksum_valid_malformed_objects_fail_closed() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let payload = &RESPONSE[..RESPONSE.len() - 20];
    // First entry has 174 inflated bytes; modify declared size, type, zlib
    // input, count, or append surplus compressed payload. Recompute SHA1 so
    // the outer envelope validator accepts the adversarial response.
    let mut cases = Vec::new();
    for (index, replacement) in [
        (20, 0x9f),
        (20, 0x9d),
        (20, 0x8e),
        (20, 0xee),
        (22, 0x00),
        (19, 2),
        (19, 4),
    ] {
        let mut bad = payload.to_vec();
        bad[index] = replacement;
        cases.push(bad);
    }
    let mut bad_adler = payload.to_vec();
    // Last byte of the first zlib stream's Adler32 trailer.
    bad_adler[140] ^= 1;
    cases.push(bad_adler);
    let mut trailing = payload.to_vec();
    trailing.push(0);
    cases.push(trailing);
    for bytes in cases {
        let response = response_with_checksum(bytes);
        let envelope = verify_fetch_envelope(&request, &response).unwrap();
        assert!(decode_fetch_pack(&request, &envelope).is_err());
    }
}

#[test]
fn real_git_delta_pack_is_explicitly_unsupported() {
    let mut refs = parse_advertisement(AD).unwrap();
    refs.branches.insert(
        "main".into(),
        include_str!("fixtures/upload-pack/delta-oid.txt")
            .trim()
            .into(),
    );
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(
        &request,
        include_bytes!("fixtures/upload-pack/delta-response.bin"),
    )
    .unwrap();
    assert_eq!(envelope.declared_object_count(), 7);
    assert_eq!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string(),
        "Git delta object unsupported"
    );
}

fn packed_blob(content: &[u8], declared_len: usize) -> Vec<u8> {
    use std::io::Write;
    let mut n = declared_len >> 4;
    let mut entry = vec![0x30 | (declared_len & 0x0f) as u8 | if n > 0 { 0x80 } else { 0 }];
    while n > 0 {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        entry.push(byte | if n > 0 { 0x80 } else { 0 });
    }
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    zlib.write_all(content).unwrap();
    entry.extend(zlib.finish().unwrap());
    entry
}

fn response_with_blobs(blobs: &[Vec<u8>]) -> Vec<u8> {
    // Retain the real Git-generated commit/tree/blob objects, append the
    // synthetic objects and recalculate header count and pack digest.
    let mut response = RESPONSE[..RESPONSE.len() - 20].to_vec();
    response[16..20].copy_from_slice(&(3 + blobs.len() as u32).to_be_bytes());
    for blob in blobs {
        response.extend(blob);
    }
    response_with_checksum(response)
}

#[test]
fn empty_object_and_exact_zlib_stream_boundaries() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let response = response_with_blobs(&[packed_blob(b"", 0), packed_blob(b"a", 1)]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    assert_eq!(decoded.object_count(), 5);
    assert_eq!(
        decoded
            .get("e69de29bb2d1d6434b8b29ae775ad8c2e48c5391")
            .unwrap()
            .as_bytes(),
        b""
    );
    assert_eq!(
        decoded
            .get("2e65efe2a145dda7ee51d1741299f848e5bf752e")
            .unwrap()
            .as_bytes(),
        b"a"
    );
}

#[test]
fn rejects_duplicate_objects_even_with_valid_pack_checksum() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let response = response_with_blobs(&[packed_blob(b"fixture note\n", 13)]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert_eq!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string(),
        "duplicate Git packed object"
    );
}

#[test]
fn compressed_bomb_and_inflated_sum_limits() {
    use rescue_core::git_fetch::MAX_OBJECT_BYTES;
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let response = response_with_blobs(&[packed_blob(b"a", MAX_OBJECT_BYTES + 1)]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string()
            .contains("excessive Git packed object size")
    );

    // A small compressed payload with an oversized decompressed result, but
    // a legal declared length. The inflater must detect the mismatch without
    // allocating the attacker-controlled actual length.
    let bomb = packed_blob(&vec![0; MAX_OBJECT_BYTES + 1], 1);
    let response = response_with_blobs(&[bomb]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert!(decode_fetch_pack(&request, &envelope).is_err());

    // Individually legal, distinct objects whose sum exceeds the pack budget.
    let blobs: Vec<_> = (0..4)
        .map(|i| packed_blob(&vec![i; MAX_OBJECT_BYTES], MAX_OBJECT_BYTES))
        .collect();
    let response = response_with_blobs(&blobs);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert_eq!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string(),
        "Git pack inflated bytes exceed limit"
    );
}
