use rescue_core::{
    git_fetch::{
        DecodedPack, decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_receive_rehearsal::{
        LocalReceivePackStatus, MAX_ENCODED_WRITE_PACK_BYTES, encode_approved_git_pack,
        prepare_local_receive_pack_rehearsal, verify_local_receive_pack_report,
    },
    git_write_plan::{
        ApprovedGitWriteIntent, GitCommitReview, GitNoteWriteSelection, GitWriteLease,
        prepare_git_note_write_plan,
    },
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn output(dir: &Path, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new("git")
        .current_dir(dir)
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
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}
fn git(dir: &Path, args: &[&str], stdin: &[u8]) -> Vec<u8> {
    let response = output(dir, args, stdin);
    assert!(
        response.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&response.stderr)
    );
    response.stdout
}
fn rev(dir: &Path, spec: &str) -> String {
    String::from_utf8(git(dir, &["rev-parse", spec], b""))
        .unwrap()
        .trim()
        .to_owned()
}
struct Fixture {
    _root: tempfile::TempDir,
    work: PathBuf,
    bare: PathBuf,
    old: String,
    blob: String,
    old_pack: DecodedPack,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join("work");
        let bare = root.path().join("bare");
        git(
            root.path(),
            &["init", "-q", "-b", "main", "--object-format=sha1", "work"],
            b"",
        );
        git(
            root.path(),
            &["init", "-q", "--bare", "--object-format=sha1", "bare"],
            b"",
        );
        fs::create_dir(work.join("Docs")).unwrap();
        fs::write(work.join("Docs/Note.md"), b"old note\n").unwrap();
        fs::write(work.join("Docs/Other.md"), b"other note\n").unwrap();
        git(&work, &["add", "-A"], b"");
        git(&work, &["commit", "-qm", "initial"], b"");
        git(
            &bare,
            &[
                "fetch",
                "-q",
                "--no-tags",
                work.to_str().unwrap(),
                "refs/heads/main:refs/heads/main",
            ],
            b"",
        );
        git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"], b"");
        git(
            &bare,
            &["config", "receive.denyNonFastForwards", "true"],
            b"",
        );
        git(&bare, &["config", "receive.denyDeletes", "true"], b"");
        let old = rev(&work, "HEAD");
        let blob = rev(&work, "HEAD:Docs/Note.md");
        let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
        ad.extend(git(
            &work,
            &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
            b"",
        ));
        let req = prepare_shallow_branch_fetch(&ad, "main").unwrap();
        let response = git(
            &work,
            &["upload-pack", "--stateless-rpc", "."],
            req.as_bytes(),
        );
        let old_pack =
            decode_fetch_pack(&req, &verify_fetch_envelope(&req, &response).unwrap()).unwrap();
        Self {
            _root: root,
            work,
            bare,
            old,
            blob,
            old_pack,
        }
    }
    fn approved(&self) -> ApprovedGitWriteIntent {
        let plan = prepare_git_note_write_plan(
            &self.old_pack,
            GitNoteWriteSelection {
                owner: "fixture-owner",
                repo: "fixture-repo",
                branch: "main",
                reviewed_old_commit: &self.old,
                path: "Docs/Note.md",
                reviewed_old_blob: &self.blob,
            },
            "new exact note\r\n",
            GitCommitReview {
                author_name: "Fixture",
                author_email: "fixture@example.invalid",
                unix_seconds: 1700000000,
                timezone: "+0000",
                message: "one local rehearsal",
            },
        )
        .unwrap();
        let digest = plan.digest().to_owned();
        plan.confirm(&digest, self.lease()).unwrap()
    }
    fn lease(&self) -> GitWriteLease<'_> {
        GitWriteLease {
            owner: "fixture-owner",
            repo: "fixture-repo",
            branch: "main",
            observed_tip: &self.old,
        }
    }
    fn advertisement(&self) -> Vec<u8> {
        git(
            &self.bare,
            &["receive-pack", "--stateless-rpc", "--advertise-refs", "."],
            b"",
        )
    }
    fn receive(&self, request: &[u8]) -> Output {
        // Test-only actual Git process, on a temporary bare fixture, never
        // a user repository, URL, remote server, or credentialed transport.
        output(
            &self.bare,
            &["receive-pack", "--stateless-rpc", "."],
            request,
        )
    }
}

#[test]
fn real_local_receive_pack_accepts_exact_nonforce_single_note_intent() {
    let fixture = Fixture::new();
    let approved = fixture.approved();
    let new = approved.intent().new_oid().to_owned();
    let pack = encode_approved_git_pack(&approved).unwrap();
    assert_eq!(&pack[..4], b"PACK");
    assert_eq!(&pack[4..8], &2u32.to_be_bytes());
    assert!(pack.len() <= MAX_ENCODED_WRITE_PACK_BYTES);
    assert_eq!(
        u32::from_be_bytes(pack[8..12].try_into().unwrap()) as usize,
        approved.objects().len()
    );
    let rehearsal =
        prepare_local_receive_pack_rehearsal(approved, fixture.lease(), &fixture.advertisement())
            .unwrap();
    assert_eq!(rehearsal.reference(), "refs/heads/main");
    assert_eq!(rehearsal.old_oid(), fixture.old);
    assert_eq!(rehearsal.new_oid(), new);
    assert_eq!(rehearsal.pack_bytes(), pack);
    assert!(rehearsal.request_bytes().ends_with(&pack));
    let request = rehearsal.request_bytes();
    let packet_len =
        usize::from_str_radix(std::str::from_utf8(&request[..4]).unwrap(), 16).unwrap();
    assert_eq!(
        &request[4..packet_len],
        format!("{} {new} refs/heads/main\0report-status\n", fixture.old).as_bytes()
    );
    assert_eq!(&request[packet_len..packet_len + 4], b"0000");
    assert_eq!(&request[packet_len + 4..], pack);
    let result = fixture.receive(rehearsal.request_bytes());
    assert!(result.status.success());
    assert_eq!(
        verify_local_receive_pack_report(&rehearsal, &result.stdout).unwrap(),
        LocalReceivePackStatus::ReportedAccepted
    );
    assert_eq!(rev(&fixture.bare, "refs/heads/main"), new);
    assert_eq!(
        git(
            &fixture.bare,
            &["show", &format!("{new}:Docs/Note.md")],
            b""
        ),
        b"new exact note\r\n"
    );
    assert_eq!(
        git(
            &fixture.bare,
            &["show", &format!("{new}:Docs/Other.md")],
            b""
        ),
        b"other note\n"
    );
    assert_eq!(
        String::from_utf8(git(
            &fixture.bare,
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "-r",
                &fixture.old,
                &new
            ],
            b""
        ))
        .unwrap()
        .trim(),
        "Docs/Note.md"
    );
    assert_eq!(rev(&fixture.work, "HEAD"), fixture.old);
}

#[test]
fn stale_sibling_race_cannot_overwrite_newer_local_branch() {
    let fixture = Fixture::new();
    let prepared = prepare_local_receive_pack_rehearsal(
        fixture.approved(),
        fixture.lease(),
        &fixture.advertisement(),
    )
    .unwrap();
    // Advance fixture branch independently after advertisement; the approved
    // new commit is now a sibling of actual tip, not its descendant.
    fs::write(
        fixture.work.join("Docs/Other.md"),
        b"independently changed note\n",
    )
    .unwrap();
    git(&fixture.work, &["add", "-A"], b"");
    git(&fixture.work, &["commit", "-qm", "independent update"], b"");
    let sibling = rev(&fixture.work, "HEAD");
    git(
        &fixture.bare,
        &[
            "fetch",
            "-q",
            fixture.work.to_str().unwrap(),
            "refs/heads/main:refs/heads/main",
        ],
        b"",
    );
    assert_ne!(sibling, prepared.new_oid());
    assert!(
        prepare_local_receive_pack_rehearsal(
            fixture.approved(),
            fixture.lease(),
            &fixture.advertisement()
        )
        .is_err()
    );
    let result = fixture.receive(prepared.request_bytes());
    assert_eq!(
        verify_local_receive_pack_report(&prepared, &result.stdout).unwrap(),
        LocalReceivePackStatus::ReportedRejected
    );
    assert_eq!(rev(&fixture.bare, "refs/heads/main"), sibling);
}

#[test]
fn absent_and_duplicate_advertised_branch_reject_creation_or_ambiguity() {
    let fixture = Fixture::new();
    let ad = fixture.advertisement();
    let record = format!("{} refs/heads/main\n", fixture.old);
    let mut duplicate = ad[..ad.len() - 4].to_vec();
    duplicate.extend(format!("{:04x}{record}", record.len() + 4).as_bytes());
    duplicate.extend(b"0000");
    assert!(
        prepare_local_receive_pack_rehearsal(fixture.approved(), fixture.lease(), &duplicate)
            .is_err()
    );

    // Another existing branch is not a fallback for the reviewed branch.
    git(
        &fixture.bare,
        &["update-ref", "refs/heads/other", &fixture.old],
        b"",
    );
    let valid_multi = fixture.advertisement();
    let prep =
        prepare_local_receive_pack_rehearsal(fixture.approved(), fixture.lease(), &valid_multi)
            .unwrap();
    assert_eq!(prep.reference(), "refs/heads/main");
    git(
        &fixture.bare,
        &["update-ref", "-d", "refs/heads/main", &fixture.old],
        b"",
    );
    assert!(
        prepare_local_receive_pack_rehearsal(
            fixture.approved(),
            fixture.lease(),
            &fixture.advertisement()
        )
        .is_err()
    );
}

#[test]
fn advertisement_and_report_framing_fail_closed_without_extra_ref() {
    let fixture = Fixture::new();
    let ad = fixture.advertisement();
    for bad in [
        String::from_utf8(ad.clone())
            .unwrap()
            .replace("report-status ", "report-statux ")
            .into_bytes(),
        String::from_utf8(ad.clone())
            .unwrap()
            .replace("object-format=sha1", "object-format=sha2")
            .into_bytes(),
        ad[..ad.len() - 1].to_vec(),
    ] {
        assert!(
            prepare_local_receive_pack_rehearsal(fixture.approved(), fixture.lease(), &bad)
                .is_err()
        );
    }
    let wrong = GitWriteLease {
        branch: "other",
        ..fixture.lease()
    };
    assert!(prepare_local_receive_pack_rehearsal(fixture.approved(), wrong, &ad).is_err());
    let prep =
        prepare_local_receive_pack_rehearsal(fixture.approved(), fixture.lease(), &ad).unwrap();
    let response = fixture.receive(prep.request_bytes()).stdout;
    assert_eq!(
        verify_local_receive_pack_report(&prep, &response).unwrap(),
        LocalReceivePackStatus::ReportedAccepted
    );
    for bad in [
        response[..response.len() - 1].to_vec(),
        [response.as_slice(), b"0000"].concat(),
        String::from_utf8(response.clone())
            .unwrap()
            .replace("refs/heads/main", "refs/heads/evil")
            .into_bytes(),
        vec![0; 65537],
    ] {
        assert!(verify_local_receive_pack_report(&prep, &bad).is_err());
    }
}
