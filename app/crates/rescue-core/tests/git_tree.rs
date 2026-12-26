use rescue_core::{
    git_fetch::{DecodedPack, decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
    git_remote::{RemoteRefs, parse_advertisement},
    git_tree::{MAX_TREE_DEPTH, MAX_TREE_ENTRIES, validate_wanted_tree},
};
use std::io::Write;

fn oid(kind: &str, bytes: &[u8]) -> String {
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    hasher.update(format!("{kind} {}\0", bytes.len()).as_bytes());
    hasher.update(bytes);
    hasher.try_finalize().unwrap().to_string()
}

fn raw_oid(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn tree_entry(mode: &str, name: &[u8], id: &str) -> Vec<u8> {
    let mut bytes = mode.as_bytes().to_vec();
    bytes.push(b' ');
    bytes.extend_from_slice(name);
    bytes.push(0);
    bytes.extend(raw_oid(id));
    bytes
}

fn pack(objects: &[(&str, Vec<u8>)], wanted: &str) -> DecodedPack {
    let mut response = b"0008NAK\nPACK\0\0\0\x02".to_vec();
    response.extend((objects.len() as u32).to_be_bytes());
    for (kind, body) in objects {
        let kind = match *kind {
            "commit" => 1,
            "tree" => 2,
            "blob" => 3,
            _ => panic!(),
        };
        let mut remaining = body.len() >> 4;
        response.push((kind << 4) | (body.len() as u8 & 15) | if remaining > 0 { 128 } else { 0 });
        while remaining > 0 {
            let part = (remaining & 127) as u8;
            remaining >>= 7;
            response.push(part | if remaining > 0 { 128 } else { 0 });
        }
        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        zlib.write_all(body).unwrap();
        response.extend(zlib.finish().unwrap());
    }
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    hasher.update(&response[8..]);
    response.extend(hasher.try_finalize().unwrap().as_slice());
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [("main".into(), wanted.into())].into(),
    };
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    decode_fetch_pack(&request, &envelope).unwrap()
}

fn commit(tree: &str) -> Vec<u8> {
    format!("tree {tree}\nauthor Fixture <fixture@example.invalid> 1 +0000\ncommitter Fixture <fixture@example.invalid> 1 +0000\n\nfixture\n").into_bytes()
}

fn with_root(mut rest: Vec<(&str, Vec<u8>)>, tree: Vec<u8>) -> DecodedPack {
    let root_id = oid("tree", &tree);
    let wanted_body = commit(&root_id);
    let wanted = oid("commit", &wanted_body);
    rest.push(("tree", tree));
    rest.push(("commit", wanted_body));
    pack(&rest, &wanted)
}

#[test]
fn real_git_fixture_lists_exact_markdown_metadata() {
    let refs =
        parse_advertisement(include_bytes!("fixtures/upload-pack/advertisement.bin")).unwrap();
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(
        &request,
        include_bytes!("fixtures/upload-pack/response.bin"),
    )
    .unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    let result = validate_wanted_tree(&decoded).unwrap();
    assert_eq!(result.commit_id(), request.object_id());
    assert_eq!(
        result.root_tree_id(),
        "b5723556a3cf941b97786d0f0b04477fb7c2a158"
    );
    assert_eq!(result.entry_count(), 1);
    assert_eq!(result.markdown().len(), 1);
    let note = &result.markdown()[0];
    assert_eq!(note.path(), "Note.md");
    assert_eq!(note.object_id(), "796e90dba6761fd6e44aed9b91fa535a6fb42872");
    assert_eq!(note.byte_count(), 13);
}

#[test]
fn nested_repeated_subtree_validates_each_path_without_extracting() {
    let blob = b"# Story\n".to_vec();
    let id = oid("blob", &blob);
    let child = tree_entry("100644", b"Note.md", &id);
    let child_id = oid("tree", &child);
    let mut root = tree_entry("40000", b"Docs", &child_id);
    root.extend(tree_entry("40000", b"Mirror", &child_id));
    root.extend(tree_entry("100644", b"Other.txt", &id));
    let decoded = with_root(vec![("blob", blob), ("tree", child)], root);
    let result = validate_wanted_tree(&decoded).unwrap();
    assert_eq!(result.entry_count(), 5);
    assert_eq!(
        result
            .markdown()
            .iter()
            .map(|x| x.path())
            .collect::<Vec<_>>(),
        ["Docs/Note.md", "Mirror/Note.md"]
    );
}

#[test]
fn unsafe_names_modes_and_truncated_entries_are_rejected() {
    let blob = b"note".to_vec();
    let id = oid("blob", &blob);
    for (mode, name) in [
        ("120000", b"link.md".as_slice()),
        ("160000", b"module"),
        ("0100644", b"note.md"),
        ("100644", b"../x.md"),
        ("100644", b".git"),
        ("100644", b".GIT"),
        ("100644", b"a\\b.md"),
        ("100644", b"bad\n.md"),
        ("100644", b"dot."),
        ("100644", b""),
        ("100644", &[0xff]),
        ("100644", b".."),
    ] {
        let decoded = with_root(vec![("blob", blob.clone())], tree_entry(mode, name, &id));
        assert!(validate_wanted_tree(&decoded).is_err(), "{mode} {name:?}");
    }
    let mut malformed = tree_entry("100644", b"note.md", &id);
    malformed.pop();
    assert!(validate_wanted_tree(&with_root(vec![("blob", blob)], malformed)).is_err());
}

#[test]
fn missing_or_wrong_kind_and_duplicate_or_unsorted_names_fail_closed() {
    let blob = b"note".to_vec();
    let id = oid("blob", &blob);
    let missing = "1111111111111111111111111111111111111111";
    for root in [
        tree_entry("100644", b"note.md", missing),
        tree_entry("40000", b"docs", &id),
        [
            tree_entry("100644", b"a.md", &id),
            tree_entry("100644", b"a.md", &id),
        ]
        .concat(),
        [
            tree_entry("100644", b"A.md", &id),
            tree_entry("100644", b"a.md", &id),
        ]
        .concat(),
        [
            tree_entry("100644", b"z.md", &id),
            tree_entry("100644", b"a.md", &id),
        ]
        .concat(),
    ] {
        assert!(validate_wanted_tree(&with_root(vec![("blob", blob.clone())], root)).is_err());
    }
}

#[test]
fn malformed_root_commit_and_missing_tree_are_not_validated() {
    let root = Vec::new();
    let id = oid("tree", &root);
    for body in [
        b"tree not-an-oid\n\n".to_vec(),
        format!("tree {id}\ntree {id}\nauthor a\ncommitter a\n\n").into_bytes(),
        format!("tree {id}\nauthor a\ncommitter a").into_bytes(),
        commit("1111111111111111111111111111111111111111"),
    ] {
        let wanted = oid("commit", &body);
        assert!(
            validate_wanted_tree(&pack(&[("tree", root.clone()), ("commit", body)], &wanted))
                .is_err()
        );
    }
}

#[test]
fn graph_expansion_depth_and_entry_budgets_reject_repeated_paths() {
    let blob = b"note".to_vec();
    let id = oid("blob", &blob);
    let mut child = tree_entry("100644", b"note.md", &id);
    let mut rest = vec![("blob", blob)];
    for _ in 0..MAX_TREE_DEPTH {
        let child_id = oid("tree", &child);
        rest.push(("tree", child));
        child = tree_entry("40000", b"a", &child_id);
    }
    assert!(validate_wanted_tree(&with_root(rest, child)).is_err());
    let blob = b"note".to_vec();
    let id = oid("blob", &blob);
    let mut child = tree_entry("100644", b"note.md", &id);
    let mut rest = vec![("blob", blob)];
    for _ in 0..MAX_TREE_ENTRIES.ilog2() + 1 {
        let child_id = oid("tree", &child);
        rest.push(("tree", child));
        child = [
            tree_entry("40000", b"a", &child_id),
            tree_entry("40000", b"b", &child_id),
        ]
        .concat();
    }
    assert!(validate_wanted_tree(&with_root(rest, child)).is_err());
}

#[test]
fn actual_git_nested_commit_ignores_untraversed_parent_history_and_hidden_notes() {
    use std::{
        fs,
        process::{Command, Stdio},
    };
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(output.status.success(), "git command failed: {:?}", args);
        output.stdout
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    git(&["config", "user.name", "Fixture"]);
    git(&["config", "user.email", "fixture@example.invalid"]);
    fs::write(dir.path().join("Old.md"), "# Old note\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "initial"]);
    fs::create_dir_all(dir.path().join("Docs")).unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    fs::write(dir.path().join("Docs/Note.md"), "# Nested note\n").unwrap();
    fs::write(dir.path().join(".obsidian/Private.md"), "# Hidden note\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "nested"]);
    let wanted = String::from_utf8(git(&["rev-parse", "HEAD"]))
        .unwrap()
        .trim()
        .to_owned();
    // Explicit current-snapshot objects omit parent history while retaining
    // reused old blobs: this validates current reachability, not full history.
    let listed = String::from_utf8(git(&["ls-tree", "-r", "-t", "HEAD"])).unwrap();
    let root = String::from_utf8(git(&["rev-parse", "HEAD^{tree}"]))
        .unwrap()
        .trim()
        .to_owned();
    let mut ids = std::collections::BTreeSet::from([wanted.clone(), root]);
    for line in listed.lines() {
        ids.insert(line.split_whitespace().nth(2).unwrap().to_owned());
    }
    let mut child = Command::new("git")
        .current_dir(dir.path())
        .args(["pack-objects", "--stdout", "--window=0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    for id in ids {
        writeln!(&mut child.stdin.as_mut().unwrap(), "{id}").unwrap();
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let mut response = b"0008NAK\n".to_vec();
    response.extend(output.stdout);
    let refs = RemoteRefs {
        head: None,
        default_branch: None,
        branches: [("main".into(), wanted.clone())].into(),
    };
    let request = prepare_branch_fetch(&refs, "main").unwrap();
    let envelope = verify_fetch_envelope(&request, &response).unwrap();
    let decoded = decode_fetch_pack(&request, &envelope).unwrap();
    let parent = String::from_utf8(git(&["rev-parse", "HEAD^"])).unwrap();
    assert!(decoded.get(parent.trim()).is_none());
    let result = validate_wanted_tree(&decoded).unwrap();
    assert_eq!(
        result
            .markdown()
            .iter()
            .map(|x| x.path())
            .collect::<Vec<_>>(),
        ["Docs/Note.md", "Old.md"]
    );
    assert_eq!(result.skipped_markdown_count(), 1);
}

#[test]
fn huge_repeated_blob_and_total_path_byte_expansion_are_bounded() {
    let blob = vec![b'x'; 1024 * 1024];
    let id = oid("blob", &blob);
    let mut root = Vec::new();
    for i in 0..9 {
        root.extend(tree_entry("100644", format!("{i}.bin").as_bytes(), &id));
    }
    let decoded = with_root(vec![("blob", blob)], root);
    assert!(validate_wanted_tree(&decoded).is_err());
    let blob = b"note".to_vec();
    let id = oid("blob", &blob);
    let mut root = Vec::new();
    for i in 0..2200 {
        let name = format!("{i:04}{}", "a".repeat(245));
        root.extend(tree_entry("100644", name.as_bytes(), &id));
    }
    let decoded = with_root(vec![("blob", blob)], root);
    assert!(validate_wanted_tree(&decoded).is_err());
}

#[test]
fn safe_graph_skips_invalid_markdown_bodies_and_never_returns_them_as_candidates() {
    let valid = b"# Valid".to_vec();
    let invalid_utf8 = vec![0xff];
    let invalid_blank = b" \n".to_vec();
    let invalid_control = b"text\0control".to_vec();
    let too_large = vec![b'x'; 65537];
    let mut root = Vec::new();
    let mut rest = vec![];
    for (name, body) in [
        ("a.md", invalid_utf8),
        ("b.md", invalid_blank),
        ("c.md", invalid_control),
        ("d.md", too_large),
        ("e.md", valid),
    ] {
        root.extend(tree_entry("100644", name.as_bytes(), &oid("blob", &body)));
        rest.push(("blob", body));
    }
    let decoded = with_root(rest, root);
    let graph = validate_wanted_tree(&decoded).unwrap();
    assert_eq!(graph.entry_count(), 5);
    assert_eq!(graph.skipped_markdown_count(), 4);
    assert_eq!(graph.markdown()[0].path(), "e.md");
}
