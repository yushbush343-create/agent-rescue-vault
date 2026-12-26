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
fn real_git_ref_and_ofs_delta_packs_match_git_objects() {
    let mut refs = parse_advertisement(AD).unwrap();
    refs.branches.insert(
        "main".into(),
        include_str!("fixtures/upload-pack/delta-oid.txt")
            .trim()
            .into(),
    );
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    for response in [
        include_bytes!("fixtures/upload-pack/delta-response.bin").as_slice(),
        include_bytes!("fixtures/upload-pack/ofs-delta-response.bin").as_slice(),
    ] {
        let envelope = verify_fetch_envelope(&request, response).unwrap();
        assert_eq!(envelope.declared_object_count(), 7);
        let decoded = decode_fetch_pack(&request, &envelope).unwrap();
        assert_eq!(decoded.object_count(), 7);
        let old: String = (0..700)
            .map(|i| format!("Test line {i:04} shared material and content for fixture object\n"))
            .collect();
        let changed = old.replace("Test line 0345", "Changed line 0345");
        assert_eq!(
            decoded
                .get("939849c6824a6d90f31d028dee44a7ed83b92860")
                .unwrap()
                .as_bytes(),
            old.as_bytes()
        );
        assert_eq!(
            decoded
                .get("2abffc01a5616d5ec92942fa337162c797d2a189")
                .unwrap()
                .as_bytes(),
            changed.as_bytes()
        );
    }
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

fn blob_oid(content: &[u8]) -> String {
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    hasher.update(format!("blob {}\0", content.len()).as_bytes());
    hasher.update(content);
    hasher.try_finalize().unwrap().to_string()
}

fn ref_delta(base: &str, program: &[u8]) -> Vec<u8> {
    let mut entry = packed_blob(program, program.len());
    entry[0] = (entry[0] & 0x8f) | 0x70;
    let header_len = entry.iter().position(|b| b & 0x80 == 0).unwrap() + 1;
    let oid = gix_hash::ObjectId::from_hex(base.as_bytes()).unwrap();
    entry.splice(header_len..header_len, oid.as_slice().iter().copied());
    entry
}

fn delta_varint(mut n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        out.push(byte | if n != 0 { 0x80 } else { 0 });
        if n == 0 {
            break;
        }
    }
    out
}

fn delta_insert(source_len: usize, output: &[u8]) -> Vec<u8> {
    assert!(!output.is_empty() && output.len() < 128);
    let mut p = delta_varint(source_len);
    p.extend(delta_varint(output.len()));
    p.push(output.len() as u8);
    p.extend(output);
    p
}

#[test]
fn resolves_forward_ref_delta_chains_and_mixed_copy_insert() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let base = blob_oid(b"fixture note\n");
    let first = b"fixture NEW\n";
    // Copy first 8 bytes at offset 0 and insert four; source length 13.
    let p = [13, 12, 0x90, 8, 4, b'N', b'E', b'W', b'\n'];
    let d1 = ref_delta(&base, &p);
    let d2 = ref_delta(&blob_oid(first), &delta_insert(first.len(), b"second"));
    // Dependency is later in the pack; no external object lookup.
    let response = response_with_blobs(&[d2, d1]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    assert_eq!(decoded.get(&blob_oid(first)).unwrap().as_bytes(), first);
    assert_eq!(
        decoded.get(&blob_oid(b"second")).unwrap().as_bytes(),
        b"second"
    );
}

#[test]
fn malformed_delta_program_missing_and_nonentry_bases_are_rejected() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let base = blob_oid(b"fixture note\n");
    let programs: &[&[u8]] = &[
        &[12, 1, 1, b'a'],                   // source mismatch
        &[13, 2, 1, b'a'],                   // result mismatch
        &[13, 1, 0],                         // reserved opcode
        &[13, 1, 1],                         // truncated insert
        &[13, 1, 0x91],                      // truncated copy parameters
        &[13, 1, 0x91, 13, 1],               // copy outside base
        &[13, 1, 0x90, 2],                   // copy beyond result
        &[13, 1, 1, b'a', 1, b'b'],          // trailing extra result
        &[0x8d, 0, 1, 1, b'a'],              // overlong source size
        &[13, 0xff, 0xff, 0xff, 0xff, 0x7f], // oversize result
    ];
    let mut entries: Vec<_> = programs.iter().map(|p| ref_delta(&base, p)).collect();
    entries.push(ref_delta(&"11".repeat(20), &delta_insert(13, b"a"))); // absent base
    // A second valid size (5) and an OFS distance of one byte points inside
    // the previous compressed entry, not to a true pack entry.
    let mut ofs = packed_blob(&[13, 2, 2, b'a', b'b'], 5);
    ofs[0] = (ofs[0] & 0x8f) | 0x60;
    ofs.insert(1, 1);
    entries.push(ofs);
    for entry in entries {
        let response = response_with_blobs(&[entry]);
        let envelope = verify_fetch_envelope(&request, &response).unwrap();
        assert!(decode_fetch_pack(&request, &envelope).is_err());
    }
}

#[test]
fn delta_chain_depth_and_repeated_base_work_are_bounded() {
    use rescue_core::git_fetch::MAX_OBJECT_BYTES;
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let mut base = b"fixture note\n".to_vec();
    let mut entries = Vec::new();
    for i in 0..40u8 {
        let output = [i];
        entries.push(ref_delta(
            &blob_oid(&base),
            &delta_insert(base.len(), &output),
        ));
        base = output.to_vec();
    }
    entries.reverse();
    let response = response_with_blobs(&entries);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string()
            .contains("delta depth")
    );

    let huge_base = vec![b'X'; MAX_OBJECT_BYTES];
    let oid = blob_oid(&huge_base);
    let mut entries = vec![packed_blob(&huge_base, huge_base.len())];
    for i in 0..40u8 {
        entries.push(ref_delta(&oid, &delta_insert(huge_base.len(), &[i])));
    }
    let response = response_with_blobs(&entries);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string()
            .contains("delta work")
    );
}

#[test]
fn implicit_copy_size_and_delta_reconstruction_budget() {
    use rescue_core::git_fetch::MAX_OBJECT_BYTES;
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let source = vec![b'B'; MAX_OBJECT_BYTES];
    let oid = blob_oid(&source);
    let base = packed_blob(&source, source.len());

    // A copy opcode with no explicit length means 65536 bytes. Offset 65536
    // is encoded using only the third little-endian offset byte.
    let mut program = delta_varint(source.len());
    program.extend(delta_varint(65536));
    program.extend([0x84, 1]);
    let response = response_with_blobs(&[base.clone(), ref_delta(&oid, &program)]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    let expected = &source[65536..131072];
    assert_eq!(
        decoded.get(&blob_oid(expected)).unwrap().as_bytes(),
        expected
    );

    // The programs are tiny, but each reconstructs a distinct 2 MiB blob.
    // The independent output budget must reject this before allocating the
    // final oversized result even though the inflated input budget is legal.
    let mut entries = vec![base];
    for i in 0..4 {
        let mut program = delta_varint(source.len());
        program.extend(delta_varint(MAX_OBJECT_BYTES));
        program.extend([0xf0, 0xff, 0xff, 0x1f, 1, i]); // copy 2 MiB - 1, insert 1
        entries.push(ref_delta(&oid, &program));
    }
    let response = response_with_blobs(&entries);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert_eq!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string(),
        "Git pack reconstructed bytes exceed limit"
    );
}

#[test]
fn invalid_ofs_distance_and_missing_ref_chains_fail_closed() {
    let request = prepare_branch_fetch(&parse_advertisement(AD).unwrap(), "main").unwrap();
    let data = &[13, 1, 1, b'a'];
    let mut entries = Vec::new();
    for bad_offset in [vec![0], vec![0xff; 12], vec![0x81, 0x7f]] {
        let mut ofs = packed_blob(data, data.len());
        ofs[0] = (ofs[0] & 0x8f) | 0x60;
        ofs.splice(1..1, bad_offset);
        entries.push(ofs);
    }
    for entry in entries {
        let response = response_with_blobs(&[entry]);
        let envelope = verify_fetch_envelope(&request, &response).unwrap();
        assert!(decode_fetch_pack(&request, &envelope).is_err());
    }
    let response = response_with_blobs(&[
        ref_delta(&"a1".repeat(20), &delta_insert(1, b"b")),
        ref_delta(&"b2".repeat(20), &delta_insert(1, b"a")),
    ]);
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    assert_eq!(
        decode_fetch_pack(&request, &envelope)
            .unwrap_err()
            .to_string(),
        "Git delta base missing or cyclic"
    );
}

use rescue_core::git_fetch::prepare_shallow_branch_fetch;
const SHALLOW_AD: &[u8] = include_bytes!("fixtures/upload-pack/shallow-advertisement.bin");
const SHALLOW_RESPONSE: &[u8] = include_bytes!("fixtures/upload-pack/shallow-response.bin");

#[test]
fn real_git_depth_one_request_and_response() {
    let request = prepare_shallow_branch_fetch(SHALLOW_AD, "main").unwrap();
    assert!(request.is_shallow());
    assert_eq!(
        request.object_id(),
        include_str!("fixtures/upload-pack/shallow-oid.txt").trim()
    );
    assert_eq!(
        request.as_bytes(),
        include_bytes!("fixtures/upload-pack/shallow-request.bin")
    );
    let envelope = verify_fetch_envelope(&request, SHALLOW_RESPONSE).unwrap();
    assert_eq!(envelope.shallow_tip(), Some(request.object_id()));
    let pack = decode_fetch_pack(&request, &envelope).unwrap();
    assert_eq!(pack.shallow_tip(), Some(request.object_id()));
    assert_eq!(pack.object_count(), 3);
    let commit = pack.get(request.object_id()).unwrap().as_bytes();
    let text = std::str::from_utf8(commit).unwrap();
    let parent = text
        .lines()
        .find_map(|line| line.strip_prefix("parent "))
        .unwrap();
    assert!(pack.get(parent).is_none()); // history excluded, not complete clone
    assert!(text.ends_with("\n\nupdate\n"));
    let snapshot = rescue_core::git_tree::validate_wanted_tree(&pack).unwrap();
    assert_eq!(snapshot.markdown().len(), 1);
    let note = &snapshot.markdown()[0];
    assert_eq!(note.path(), "Note.md");
    assert_eq!(
        pack.get(note.object_id()).unwrap().as_bytes(),
        b"fixture current note\n"
    );

    let root_request = prepare_shallow_branch_fetch(AD, "main").unwrap();
    let root_response = include_bytes!("fixtures/upload-pack/shallow-root-response.bin");
    let root_envelope = verify_fetch_envelope(&root_request, root_response).unwrap();
    assert_eq!(
        decode_fetch_pack(&root_request, &root_envelope)
            .unwrap()
            .object_count(),
        3
    );
}

#[test]
fn shallow_requires_exact_advertised_capability_and_branch() {
    let ad = String::from_utf8(SHALLOW_AD.to_vec()).unwrap();
    // Replace the seven-byte token without changing pkt-line lengths.
    for replacement in ["shallox", "shallow=x"] {
        let changed = ad.replace(" shallow ", &format!(" {replacement} "));
        // The second mutation also changes the length; both must fail closed.
        assert!(prepare_shallow_branch_fetch(changed.as_bytes(), "main").is_err());
    }
    assert!(prepare_shallow_branch_fetch(SHALLOW_AD, "unknown").is_err());
}

#[test]
fn shallow_metadata_must_bind_exactly_one_tip_and_flush() {
    let shallow = prepare_shallow_branch_fetch(SHALLOW_AD, "main").unwrap();
    let whole = prepare_branch_fetch(&parse_advertisement(SHALLOW_AD).unwrap(), "main").unwrap();
    assert!(verify_fetch_envelope(&whole, SHALLOW_RESPONSE).is_err());
    // A checksummed pack lacks shallow framing in whole-history mode.
    assert!(verify_fetch_envelope(&shallow, &SHALLOW_RESPONSE[56..]).is_err());
    let mut bad_oid = SHALLOW_RESPONSE.to_vec();
    bad_oid[12] ^= 1;
    assert!(verify_fetch_envelope(&shallow, &bad_oid).is_err());
    let mut bad_flush = SHALLOW_RESPONSE.to_vec();
    bad_flush[55] = b'1';
    assert!(verify_fetch_envelope(&shallow, &bad_flush).is_err());
    let mut multiple = SHALLOW_RESPONSE[..52].to_vec();
    multiple.extend_from_slice(SHALLOW_RESPONSE);
    assert!(verify_fetch_envelope(&shallow, &multiple).is_err());
    let mut unshallow = format!("0036unshallow {}", shallow.object_id()).into_bytes();
    unshallow.extend_from_slice(&SHALLOW_RESPONSE[52..]);
    assert!(verify_fetch_envelope(&shallow, &unshallow).is_err());
    let mut newline = format!("0035shallow {}\n", shallow.object_id()).into_bytes();
    newline.extend_from_slice(&SHALLOW_RESPONSE[52..]);
    let envelope = verify_fetch_envelope(&shallow, &newline).unwrap();
    assert_eq!(envelope.shallow_tip(), Some(shallow.object_id()));
    assert!(decode_fetch_pack(&whole, &envelope).is_err()); // no mode confusion
    for len in [0, 4, 51, 55, 63, SHALLOW_RESPONSE.len() - 1] {
        assert!(verify_fetch_envelope(&shallow, &SHALLOW_RESPONSE[..len]).is_err());
    }
}

#[test]
fn depth_one_rejects_extra_commit_history_despite_valid_shallow_marker() {
    let full_oid = include_str!("fixtures/upload-pack/delta-oid.txt").trim();
    let old = include_str!("fixtures/upload-pack/shallow-oid.txt").trim();
    let ad = String::from_utf8(SHALLOW_AD.to_vec())
        .unwrap()
        .replace(old, full_oid);
    let shallow = prepare_shallow_branch_fetch(ad.as_bytes(), "main").unwrap();
    let mut response = format!("0034shallow {full_oid}0000").into_bytes();
    response.extend_from_slice(include_bytes!("fixtures/upload-pack/delta-response.bin"));
    let envelope = verify_fetch_envelope(&shallow, &response).unwrap();
    assert!(decode_fetch_pack(&shallow, &envelope).is_err());
}
