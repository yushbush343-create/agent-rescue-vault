use rescue_core::{
    git_index::{ObjectFormat, inspect_bytes},
    git_remote::parse_advertisement,
    memory_library::{MemoryLibrary, TitleResolution, validate_source_path},
};

fn advertisement(lines: &[String]) -> Vec<u8> {
    let mut data = b"001e# service=git-upload-pack\n0000".to_vec();
    for line in lines {
        data.extend(format!("{:04x}{line}", line.len() + 4).bytes());
    }
    data.extend(b"0000");
    data
}

#[test]
fn empty_repository_requires_explicit_capability_record() {
    assert!(parse_advertisement(&advertisement(&[])).is_err());
    let zero_oid = "0".repeat(40);
    assert!(
        parse_advertisement(&advertisement(&[format!("{zero_oid} capabilities^{{}}\n")])).is_err()
    );
    assert!(
        parse_advertisement(&advertisement(&[format!(
            "{zero_oid} capabilities^{{}}\0object-format=sha1\n"
        )]))
        .unwrap()
        .branches
        .is_empty()
    );
}

#[test]
fn peeled_tags_require_an_advertised_base_tag() {
    let oid = "a".repeat(40);
    let peeled = "b".repeat(40);
    assert!(parse_advertisement(&advertisement(&[format!("{oid} refs/heads/main\n")])).is_err());
    assert!(
        parse_advertisement(&advertisement(&[format!(
            "{oid} refs/tags/orphan^{{}}\0multi_ack\n"
        )]))
        .is_err()
    );
    assert!(
        parse_advertisement(&advertisement(&[
            format!("{oid} refs/heads/main\0multi_ack\n"),
            format!("{oid} refs/tags/v1\n"),
            format!("{peeled} refs/tags/v1^{{}}\n"),
        ]))
        .is_ok()
    );
}

fn index_with_path(path: &[u8], stage: u16) -> Vec<u8> {
    let mut data = b"DIRC".to_vec();
    data.extend(2u32.to_be_bytes());
    data.extend(1u32.to_be_bytes());
    let start = data.len();
    let mut stat = [0u8; 40];
    stat[24..28].copy_from_slice(&0o100644u32.to_be_bytes());
    data.extend(stat);
    data.extend([1; 20]);
    data.extend(((stage << 12) | path.len() as u16).to_be_bytes());
    data.extend(path);
    data.push(0);
    while !(data.len() - start).is_multiple_of(8) {
        data.push(0);
    }
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    hasher.update(&data);
    data.extend(hasher.try_finalize().unwrap().as_slice());
    data
}

#[test]
fn malformed_non_relative_index_paths_are_not_reported_as_git_conflicts() {
    for path in [
        b"/absolute.md".as_slice(),
        b"../outside.md",
        b"Notes/../elsewhere.md",
        b"Notes//file.md",
        b"Notes/./file.md",
        b"Notes/.git/config",
        b"Notes/",
    ] {
        assert!(
            inspect_bytes(&index_with_path(path, 2), ObjectFormat::Sha1).is_err(),
            "accepted malformed path: {:?}",
            String::from_utf8_lossy(path)
        );
    }
    assert!(inspect_bytes(&index_with_path(b"../invalid.md", 0), ObjectFormat::Sha1).is_err());
    let report = inspect_bytes(
        &index_with_path(b"Notes/conflict.md", 2),
        ObjectFormat::Sha1,
    )
    .unwrap();
    assert_eq!(report.conflicts[0].path, "Notes/conflict.md");
}

#[test]
fn explicit_md_qualified_link_matches_exact_label_only() {
    let dir = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(dir.path());
    let (ordinary, _) = library
        .import_at_path(b"# Ordinary\n", Some("Notes/Plan.md"))
        .unwrap();
    let (double_md, _) = library
        .import_at_path(b"# Double extension\n", Some("Notes/Plan.md.md"))
        .unwrap();
    let (source, _) = library
        .import(b"[[Notes/Plan.md]] [[Notes/Plan.md.md]] [[Notes/Plan]]")
        .unwrap();
    let links = library.links(source).unwrap();
    assert!(links.links[0].resolution == TitleResolution::Resolved(ordinary));
    assert!(links.links[1].resolution == TitleResolution::Resolved(double_md));
    assert!(links.links[2].resolution == TitleResolution::Resolved(ordinary));
}

#[test]
fn labels_reject_bidi_controls_without_rejecting_unicode_names() {
    for separator in ['\u{061c}', '\u{200e}', '\u{202e}', '\u{2069}'] {
        assert!(validate_source_path(&format!("Notes/A{separator}B.md")).is_err());
    }
    assert!(validate_source_path("Mga Tala/Árbol 🐈.md").is_ok());
}

#[test]
fn stale_project_link_does_not_mutate_other_associations_or_body() {
    let dir = tempfile::tempdir().unwrap();
    let library = MemoryLibrary::new(dir.path());
    let (id, _) = library
        .import_at_path(b"# Private body", Some("Notes/A.md"))
        .unwrap();
    library
        .set_project_link(id, "project-a", false, true)
        .unwrap();
    library
        .set_project_link(id, "project-b", false, true)
        .unwrap();
    assert!(
        library
            .set_project_link(id, "project-b", false, true)
            .is_err()
    );
    let saved = MemoryLibrary::new(dir.path()).get(id).unwrap();
    assert_eq!(saved.project_ids, ["project-a", "project-b"]);
    assert_eq!(saved.body, "# Private body");
    assert_eq!(saved.source_path.as_deref(), Some("Notes/A.md"));
    library
        .set_project_link(id, "project-a", true, false)
        .unwrap();
    assert_eq!(library.get(id).unwrap().project_ids, ["project-b"]);
}

#[test]
fn real_git_empty_and_annotated_tag_advertisements_remain_supported() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "QA")
            .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
            .env("GIT_COMMITTER_NAME", "QA")
            .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
            .env_remove("GIT_PROTOCOL")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    let discover = || {
        let mut bytes = b"001e# service=git-upload-pack\n0000".to_vec();
        bytes.extend(git(&[
            "upload-pack",
            "--stateless-rpc",
            "--advertise-refs",
            ".",
        ]));
        parse_advertisement(&bytes).unwrap()
    };
    git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    let empty = discover();
    assert!(empty.branches.is_empty());
    assert!(empty.head.is_none());
    git(&["commit", "--allow-empty", "-qm", "fixture"]);
    git(&["tag", "-a", "v1", "-m", "fixture tag"]);
    let discovered = discover();
    assert_eq!(discovered.default_branch.as_deref(), Some("main"));
    assert_eq!(discovered.branches.get("main"), discovered.head.as_ref());
}
