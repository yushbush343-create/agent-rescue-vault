#![cfg(unix)]

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn invoke(store: &Path, inputs: [&str; 3]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(store)
        .args([
            "reconcile-note",
            "sample-vault",
            "Plans/Note.md",
            "base-1",
            inputs[0],
            "local-1",
            inputs[1],
            "remote-1",
            inputs[2],
        ])
        .output()
        .unwrap()
}

fn file_arg(path: &Path) -> String {
    format!("file:{}", path.display())
}

fn success(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn reads_explicit_file_copies_without_disclosing_bodies_or_creating_store() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let base = root.path().join("Base.md");
    let local = root.path().join("My local notes.md");
    let remote = root.path().join("Remote.md");
    fs::write(&base, b"Private body\n").unwrap();
    fs::write(&local, b"Private body\r\n").unwrap();
    fs::write(&remote, b"Remote private body\n").unwrap();
    let result = success(invoke(
        &store,
        [&file_arg(&base), &file_arg(&local), &file_arg(&remote)],
    ));
    assert!(result.contains("Conflict { local: Modified, remote: Modified }"));
    assert!(result.contains("not live Git status"));
    assert!(!result.contains("Private body"));
    assert!(!result.contains("Remote private body"));
    assert!(!result.contains(&base.display().to_string()));
    assert!(!result.contains("Base.md"));
    assert!(!store.exists());
    assert_eq!(fs::read(&base).unwrap(), b"Private body\n");
    assert_eq!(fs::read(&local).unwrap(), b"Private body\r\n");
    assert_eq!(fs::read(&remote).unwrap(), b"Remote private body\n");
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3);
}

#[test]
fn explicit_absence_is_distinct_from_empty_and_missing_file_is_error() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let empty = root.path().join("empty.md");
    fs::write(&empty, b"").unwrap();
    let arg = file_arg(&empty);
    assert!(success(invoke(&store, ["absent", &arg, "absent"])).contains("LocalOnly(Added)"));
    assert!(success(invoke(&store, [&arg, "absent", "absent"])).contains("Converged(Deleted)"));
    let missing = file_arg(&root.path().join("missing.md"));
    let result = invoke(&store, ["absent", &missing, "absent"]);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(!store.exists());
}

#[test]
fn invalid_sources_and_oversized_or_directory_snapshots_refused() {
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let excess = root.path().join("excess.md");
    fs::write(&excess, vec![0; 64 * 1024 + 1]).unwrap();
    let exact = root.path().join("exact.md");
    fs::write(&exact, vec![0; 64 * 1024]).unwrap();
    for invalid in [
        "",
        "file:",
        "unknown",
        "-",
        "present:missing",
        &file_arg(&excess),
        &file_arg(root.path()),
    ] {
        let result = invoke(&store, ["absent", invalid, "absent"]);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
    }
    assert!(
        success(invoke(&store, ["absent", &file_arg(&exact), "absent"]))
            .contains("LocalOnly(Added)")
    );
    assert!(!store.exists());
}

#[cfg(unix)]
#[test]
fn symlink_and_fifo_are_refused_without_blocking() {
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };
    let root = tempdir().unwrap();
    let store = root.path().join("absent-store");
    let note = root.path().join("source.md");
    fs::write(&note, b"secret").unwrap();
    let link = root.path().join("link.md");
    std::os::unix::fs::symlink(&note, &link).unwrap();
    assert!(
        !invoke(&store, ["absent", &file_arg(&link), "absent"])
            .status
            .success()
    );
    let fifo = root.path().join("fifo.md");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .arg(&store)
        .args([
            "reconcile-note",
            "vault",
            "Note.md",
            "b",
            "absent",
            "l",
            &file_arg(&fifo),
            "r",
            "absent",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(!status.success());
            break;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("reconciliation blocked on FIFO");
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!store.exists());
    assert_eq!(fs::read(&note).unwrap(), b"secret");
}
